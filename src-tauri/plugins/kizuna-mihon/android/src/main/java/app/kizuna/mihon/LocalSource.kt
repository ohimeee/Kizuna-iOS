package app.kizuna.mihon

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.encodeToJsonElement
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import java.io.File
import java.io.InputStream
import java.util.zip.ZipFile

/**
 * The "Local source" (id 0, as in Mihon): manga from a folder the user picks (Storage Access
 * Framework), laid out the way Mihon lays out its `local` folder, so an existing one works as is:
 *
 *   <folder>/<series>/cover.jpg              optional cover (else the first chapter's first page)
 *   <folder>/<series>/details.json           optional: title, author, artist, description, genre, status
 *   <folder>/<series>/<chapter>/  .cbz  .zip  .epub   a chapter: a folder of images or an archive
 *
 * A picked folder that itself holds a `local` folder (Mihon's storage folder) uses that one.
 * URLs are Mihon's too: a series is its folder name, a chapter is `<series>/<file name>`.
 * Image "URLs" (covers, pages) are `<kind>|<modified>|<path>`, resolved by the "image" request;
 * the modified time keeps the app's image cache from serving a page of an older copy.
 */
object LocalSource {
    const val ID = "0"
    private const val PREFS = "kizuna_local_source"
    private const val KEY_TREE = "tree"

    private val json = Json { ignoreUnknownKeys = true; encodeDefaults = true; explicitNulls = true }
    private val imageExt = setOf("jpg", "jpeg", "png", "webp", "gif", "avif", "jxl", "heif", "heic", "bmp")
    private val archiveExt = setOf("cbz", "zip", "epub")

    @Volatile private var context: Context? = null

    fun init(context: Context) {
        this.context = context.applicationContext
    }

    internal val ctx: Context get() = context ?: error("Local source isn't set up yet")

    // ---- the picked folder ------------------------------------------------------------------

    fun tree(): Uri? = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString(KEY_TREE, null)?.let(Uri::parse)

    /** Keeps the picked folder (read access already taken as persistable), releasing the old one. */
    fun setTree(uri: Uri) {
        val old = tree()
        ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putString(KEY_TREE, uri.toString()).apply()
        if (old != null && old != uri) {
            runCatching { ctx.contentResolver.releasePersistableUriPermission(old, android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION) }
        }
    }

    /** Display name of the picked folder, or null when none is picked (or access was lost). */
    fun folderName(): String? {
        val t = tree() ?: return null
        if (ctx.contentResolver.persistedUriPermissions.none { it.uri == t && it.isReadPermission }) return null
        return runCatching { stat(t, DocumentsContract.getTreeDocumentId(t))?.name }.getOrNull()
            ?: t.lastPathSegment?.substringAfterLast(':')
    }

    // ---- documents --------------------------------------------------------------------------

    private class Doc(val id: String, val name: String, val mime: String, val modified: Long) {
        val isDir get() = mime == Document.MIME_TYPE_DIR
        val ext get() = name.substringAfterLast('.', "").lowercase()
        val stem get() = if (isDir) name else name.substringBeforeLast('.')
    }

    private val columns = arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE, Document.COLUMN_LAST_MODIFIED)

    private fun stat(tree: Uri, id: String): Doc? =
        ctx.contentResolver.query(DocumentsContract.buildDocumentUriUsingTree(tree, id), columns, null, null, null)?.use { c ->
            if (c.moveToFirst()) Doc(c.getString(0), c.getString(1) ?: "", c.getString(2) ?: "", c.getLong(3)) else null
        }

    private fun children(tree: Uri, parentId: String): List<Doc> {
        val uri = DocumentsContract.buildChildDocumentsUriUsingTree(tree, parentId)
        val out = ArrayList<Doc>()
        ctx.contentResolver.query(uri, columns, null, null, null)?.use { c ->
            while (c.moveToNext()) {
                val name = c.getString(1) ?: continue
                if (name.startsWith(".")) continue
                out += Doc(c.getString(0), name, c.getString(2) ?: "", c.getLong(3))
            }
        }
        return out
    }

    private fun open(tree: Uri, doc: Doc): InputStream =
        ctx.contentResolver.openInputStream(DocumentsContract.buildDocumentUriUsingTree(tree, doc.id))
            ?: error("Couldn't open ${doc.name}")

    /** The folder holding the series: the picked one, or its `local` folder (Mihon's layout). */
    private fun root(): Pair<Uri, String> {
        val t = tree() ?: error("Choose a folder for the local source first")
        val id = DocumentsContract.getTreeDocumentId(t)
        val local = try {
            children(t, id).firstOrNull { it.isDir && it.name.equals("local", ignoreCase = true) }
        } catch (e: SecurityException) {
            error("Kizuna lost access to the local source folder; choose it again")
        }
        return t to (local?.id ?: id)
    }

    private fun series(tree: Uri, rootId: String, name: String): Doc =
        children(tree, rootId).firstOrNull { it.isDir && it.name == name } ?: error("\"$name\" isn't in the local folder anymore")

    private fun isChapter(d: Doc) = d.isDir || d.ext in archiveExt

    private fun chapterDoc(tree: Uri, rootId: String, chapterUrl: String): Doc {
        val seriesName = chapterUrl.substringBefore('/')
        val file = chapterUrl.substringAfter('/')
        val s = series(tree, rootId, seriesName)
        return children(tree, s.id).firstOrNull { it.name == file && isChapter(it) } ?: error("\"$file\" isn't in \"$seriesName\" anymore")
    }

    // ---- requests ---------------------------------------------------------------------------

    fun handle(method: String, p: JsonObject): JsonElement = when (method) {
        "popular", "latest", "search" -> listing(method, p)
        "details" -> details(p.str("url"))
        "chapters" -> chapters(p.str("url"))
        "pages" -> pages(p.str("url"))
        "image" -> image(p.str("url"), File(p.str("out")))
        else -> error("The local source can't do $method")
    }

    private fun JsonObject.str(key: String) = this[key]?.jsonPrimitive?.content ?: error("missing \"$key\"")

    private fun listing(kind: String, p: JsonObject): JsonElement {
        if ((p["page"]?.jsonPrimitive?.int ?: 1) > 1) return json.encodeToJsonElement(MangaPageDto(emptyList(), false))
        val (tree, rootId) = root()
        val query = if (kind == "search") p["query"]?.jsonPrimitive?.contentOrNull.orEmpty().trim() else ""
        var list = children(tree, rootId).filter { it.isDir && (query.isEmpty() || it.name.contains(query, ignoreCase = true)) }
        list = if (kind == "latest") list.sortedByDescending { it.modified } else list.sortedWith(compareBy(NaturalOrder) { it.name })
        val mangas = list.map { MangaDto(url = it.name, title = it.name, thumbnailUrl = "cover|${it.modified}|${it.name}") }
        return json.encodeToJsonElement(MangaPageDto(mangas, false))
    }

    private fun details(url: String): JsonElement {
        val (tree, rootId) = root()
        val s = series(tree, rootId, url)
        val files = children(tree, s.id)
        val info = files.firstOrNull { !it.isDir && it.name.equals("details.json", ignoreCase = true) }
            ?.let { d -> runCatching { open(tree, d).use { Json.parseToJsonElement(it.readBytes().decodeToString()).jsonObject } }.getOrNull() }
        fun text(key: String) = (info?.get(key) as? JsonPrimitive)?.contentOrNull?.takeIf { it.isNotBlank() }
        val genre = when (val g = info?.get("genre")) {
            is JsonArray -> g.mapNotNull { (it as? JsonPrimitive)?.contentOrNull?.trim() }.filter { it.isNotEmpty() }
            is JsonPrimitive -> g.contentOrNull.orEmpty().split(",").map { it.trim() }.filter { it.isNotEmpty() }
            else -> emptyList()
        }
        val status = (info?.get("status") as? JsonPrimitive)?.contentOrNull?.toIntOrNull() ?: 0
        val modified = maxOf(s.modified, files.maxOfOrNull { it.modified } ?: 0)
        return json.encodeToJsonElement(
            MangaDto(
                url = url,
                title = text("title") ?: url,
                thumbnailUrl = "cover|$modified|$url",
                author = text("author"),
                artist = text("artist"),
                description = text("description"),
                genre = genre,
                status = status,
                initialized = true,
            ),
        )
    }

    private fun chapters(url: String): JsonElement {
        val (tree, rootId) = root()
        val s = series(tree, rootId, url)
        val list = children(tree, s.id).filter(::isChapter).sortedWith(compareByDescending(NaturalOrder) { it.name })
        return json.encodeToJsonElement(
            list.map { ChapterDto(url = "$url/${it.name}", name = it.stem, dateUpload = it.modified, chapterNumber = chapterNumber(it.stem)) },
        )
    }

    private fun pages(chapterUrl: String): JsonElement {
        val (tree, rootId) = root()
        val doc = chapterDoc(tree, rootId, chapterUrl)
        val entries = entries(tree, doc)
        if (entries.isEmpty()) error("No pages in ${doc.name}")
        return json.encodeToJsonElement(
            entries.mapIndexed { i, e -> PageDto(i, "$chapterUrl/$e", "page|${doc.modified}|$chapterUrl|$e") },
        )
    }

    /** A chapter's images in reading order: file names in its folder, or entry names in its archive. */
    private fun entries(tree: Uri, doc: Doc): List<String> = when {
        doc.isDir -> children(tree, doc.id).filter { !it.isDir && it.ext in imageExt }.map { it.name }.sortedWith(NaturalOrder)
        doc.ext == "epub" -> withZip(tree, doc) { epubPages(it) }
        else -> withZip(tree, doc) { zipImages(it) }
    }

    private fun image(url: String, out: File): JsonElement {
        val (tree, rootId) = root()
        val parts = url.split('|', limit = 4)
        out.parentFile?.mkdirs()
        val tmp = File(out.path + ".part")
        when (parts.firstOrNull()) {
            "cover" -> writeCover(tree, rootId, parts.getOrNull(2) ?: error("bad cover $url"), tmp)
            "page" -> {
                val chapterUrl = parts.getOrNull(2) ?: error("bad page $url")
                val entry = parts.getOrNull(3) ?: error("bad page $url")
                writeEntry(tree, chapterDoc(tree, rootId, chapterUrl), entry, tmp)
            }
            else -> error("bad local image $url")
        }
        out.delete()
        check(tmp.renameTo(out)) { "Couldn't write $out" }
        return json.encodeToJsonElement(ImageDto(out.path, null))
    }

    private fun writeCover(tree: Uri, rootId: String, seriesName: String, out: File) {
        val s = series(tree, rootId, seriesName)
        val files = children(tree, s.id)
        val cover = files.firstOrNull { !it.isDir && it.stem.equals("cover", ignoreCase = true) && it.ext in imageExt }
        if (cover != null) {
            open(tree, cover).use { input -> out.outputStream().use { input.copyTo(it) } }
            return
        }
        // No cover file: the first page of the first chapter.
        val first = files.filter(::isChapter).sortedWith(compareBy(NaturalOrder) { it.name }).firstOrNull()
            ?: error("No chapters in \"$seriesName\"")
        val entry = entries(tree, first).firstOrNull() ?: error("No pages in ${first.name}")
        writeEntry(tree, first, entry, out)
    }

    private fun writeEntry(tree: Uri, chapter: Doc, entry: String, out: File) {
        if (chapter.isDir) {
            val f = children(tree, chapter.id).firstOrNull { it.name == entry } ?: error("$entry isn't in ${chapter.name} anymore")
            open(tree, f).use { input -> out.outputStream().use { input.copyTo(it) } }
        } else {
            withZip(tree, chapter) { zip ->
                val e = zip.getEntry(entry) ?: error("$entry isn't in ${chapter.name}")
                zip.getInputStream(e).use { input -> out.outputStream().use { input.copyTo(it) } }
            }
        }
    }

    // ---- archives ---------------------------------------------------------------------------

    /**
     * Opens an archive for random access. A file on the device comes as a real file descriptor,
     * which ZipFile reads through /proc; anything else (a cloud provider's pipe) is copied to the
     * cache first.
     */
    private fun <T> withZip(tree: Uri, doc: Doc, block: (ZipFile) -> T): T {
        val uri = DocumentsContract.buildDocumentUriUsingTree(tree, doc.id)
        ctx.contentResolver.openFileDescriptor(uri, "r")?.use { pfd ->
            val viaFd = runCatching { ZipFile(File("/proc/self/fd/${pfd.fd}")) }.getOrNull()
            if (viaFd != null) return viaFd.use(block)
        }
        val dir = File(ctx.cacheDir, "local-archives").apply { mkdirs() }
        val copy = File(dir, "${(doc.id + doc.modified).hashCode().toUInt()}.${doc.ext}")
        if (!copy.isFile) {
            dir.listFiles()?.filter { it.lastModified() < System.currentTimeMillis() - 86_400_000 }?.forEach { it.delete() }
            val part = File(copy.path + ".part")
            open(tree, doc).use { input -> part.outputStream().use { input.copyTo(it) } }
            check(part.renameTo(copy)) { "Couldn't copy ${doc.name}" }
        }
        return ZipFile(copy).use(block)
    }

    private fun isImageName(n: String): Boolean {
        val base = n.substringAfterLast('/')
        return !n.endsWith("/") && !base.startsWith(".") && !n.startsWith("__MACOSX") &&
            base.substringAfterLast('.', "").lowercase() in imageExt
    }

    private fun zipImages(zip: ZipFile): List<String> =
        zip.entries().asSequence().map { it.name }.filter(::isImageName).sortedWith(NaturalOrder).toList()

    /** An image EPUB's pages in spine order (each page's images), else all its images by name. */
    private fun epubPages(zip: ZipFile): List<String> {
        fun read(name: String) = zip.getEntry(name)?.let { e -> zip.getInputStream(e).use { it.readBytes().decodeToString() } }
        fun resolve(base: String, href: String): String {
            val parts = (base.substringBeforeLast('/', "").split('/') + Uri.decode(href.substringBefore('#')).split('/')).filter { it.isNotEmpty() && it != "." }
            val out = ArrayList<String>()
            for (p in parts) if (p == "..") out.removeLastOrNull() else out += p
            return out.joinToString("/")
        }
        val container = read("META-INF/container.xml")
        val opfPath = container?.let { Regex("""full-path\s*=\s*"([^"]+)"""").find(it)?.groupValues?.get(1) }
        val opf = opfPath?.let(::read)
        if (opfPath != null && opf != null) {
            val manifest = HashMap<String, String>()
            for (m in Regex("""<item\b[^>]*>""").findAll(opf)) {
                val tag = m.value
                val id = Regex("""\bid\s*=\s*"([^"]+)"""").find(tag)?.groupValues?.get(1) ?: continue
                val href = Regex("""\bhref\s*=\s*"([^"]+)"""").find(tag)?.groupValues?.get(1) ?: continue
                manifest[id] = resolve(opfPath, href)
            }
            val pages = LinkedHashSet<String>()
            for (ref in Regex("""<itemref\b[^>]*\bidref\s*=\s*"([^"]+)"""").findAll(opf)) {
                val doc = manifest[ref.groupValues[1]] ?: continue
                val html = read(doc) ?: continue
                for (img in Regex("""<(?:img|image)\b[^>]*?\b(?:src|xlink:href|href)\s*=\s*"([^"]+)"""").findAll(html)) {
                    val path = resolve(doc, img.groupValues[1])
                    if (zip.getEntry(path) != null && isImageName(path)) pages += path
                }
            }
            if (pages.isNotEmpty()) return pages.toList()
        }
        return zipImages(zip)
    }

    // ---- names ------------------------------------------------------------------------------

    private val chapterRe = Regex("""(?i)\b(?:ch(?:apter)?|ep(?:isode)?|#)\.?\s*(\d+(?:\.\d+)?)""")
    private val numberRe = Regex("""(\d+(?:\.\d+)?)""")

    /** The chapter number in a file name ("Vol.2 Ch.15.5" -> 15.5), -1 when it has none. */
    fun chapterNumber(name: String): Float =
        (chapterRe.find(name) ?: numberRe.findAll(name).lastOrNull())?.groupValues?.get(1)?.toFloatOrNull() ?: -1f

    /** "Chapter 2" before "Chapter 10". */
    object NaturalOrder : Comparator<String> {
        private val chunk = Regex("""\d+|\D+""")
        override fun compare(a: String, b: String): Int {
            val x = chunk.findAll(a.lowercase()).map { it.value }.toList()
            val y = chunk.findAll(b.lowercase()).map { it.value }.toList()
            for (i in 0 until minOf(x.size, y.size)) {
                val p = x[i]; val q = y[i]
                val c = if (p[0].isDigit() && q[0].isDigit()) {
                    p.trimStart('0').length.compareTo(q.trimStart('0').length).takeIf { it != 0 } ?: p.trimStart('0').compareTo(q.trimStart('0'))
                } else p.compareTo(q)
                if (c != 0) return c
            }
            return x.size.compareTo(y.size)
        }
    }
}
