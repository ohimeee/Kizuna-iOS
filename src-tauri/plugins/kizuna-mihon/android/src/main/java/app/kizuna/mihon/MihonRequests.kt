package app.kizuna.mihon

import eu.kanade.tachiyomi.network.NetworkHelper
import eu.kanade.tachiyomi.source.CatalogueSource
import eu.kanade.tachiyomi.source.Source
import eu.kanade.tachiyomi.source.model.MangasPage
import eu.kanade.tachiyomi.source.model.Page
import eu.kanade.tachiyomi.source.model.SChapter
import eu.kanade.tachiyomi.source.model.SManga
import eu.kanade.tachiyomi.source.online.HttpSource
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.encodeToJsonElement
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonPrimitive
import uy.kohesive.injekt.Injekt
import uy.kohesive.injekt.api.get
import java.io.File

/*
 * The requests the app's manga code sends (src-tauri/src/manga/), answered in-process. Same
 * methods, parameters and replies as the desktop ext-host (ext-host/host/.../Main.kt), so the
 * Rust side is shared.
 */

private val json = Json { ignoreUnknownKeys = true; encodeDefaults = true; explicitNulls = true }

@Serializable
data class MangaDto(
    val url: String,
    val title: String,
    val thumbnailUrl: String? = null,
    val author: String? = null,
    val artist: String? = null,
    val description: String? = null,
    val genre: List<String> = emptyList(),
    val status: Int = 0,
    val initialized: Boolean = false,
    /** Extension-private data (extension-lib 1.6); must be handed back on later calls. */
    val memo: JsonObject = JsonObject(emptyMap()),
)

@Serializable
data class MangaPageDto(val mangas: List<MangaDto>, val hasNextPage: Boolean)

@Serializable
data class ChapterDto(
    val url: String,
    val name: String,
    val dateUpload: Long,
    val chapterNumber: Float,
    val scanlator: String? = null,
    val memo: JsonObject = JsonObject(emptyMap()),
)

@Serializable
data class UpdateDto(val manga: MangaDto, val chapters: List<ChapterDto>)

@Serializable
data class PageDto(val index: Int, val url: String, val imageUrl: String?)

@Serializable
data class ImageDto(val path: String, val contentType: String?)

private fun SManga.toDto() = MangaDto(
    url = url,
    title = title,
    thumbnailUrl = thumbnail_url,
    author = author,
    artist = artist,
    description = description,
    genre = genre?.split(",")?.map { it.trim() }?.filter { it.isNotEmpty() }.orEmpty(),
    status = status,
    initialized = initialized,
    memo = memo,
)

private fun MangasPage.toDto() = MangaPageDto(mangas.map { it.toDto() }, hasNextPage)

private fun SChapter.toDto() = ChapterDto(url, name, date_upload, chapter_number, scanlator, memo)

private fun JsonObject.memo(key: String = "memo"): JsonObject = (this[key] as? JsonObject) ?: JsonObject(emptyMap())

private fun JsonObject.str(key: String) = this[key]?.jsonPrimitive?.content ?: error("missing \"$key\"")

private fun JsonObject.page() = this["page"]!!.jsonPrimitive.int

private fun mangaOf(params: JsonObject) = SManga.create().apply {
    url = params.str("url")
    title = params["title"]?.jsonPrimitive?.content ?: ""
    memo = params.memo()
}

private fun ExtensionRegistry.source(params: JsonObject): Source {
    val id = params.str("source").toLong()
    return sources[id] ?: error("Source $id is not installed")
}

private fun ExtensionRegistry.catalogue(params: JsonObject): CatalogueSource =
    source(params) as? CatalogueSource ?: error("This source can't be browsed")

suspend fun handle(reg: ExtensionRegistry, method: String, p: JsonObject): JsonElement =
    if ((p["source"] as? JsonPrimitive)?.content == LocalSource.ID) LocalSource.handle(method, p)
    else if (method.startsWith("legacy") || method == "freeSpace") LegacyDownloads.handle(method, p)
    else when (method) {
        "ping" -> JsonPrimitive("pong")
        "localFolder" -> LocalSource.folderName()?.let(::JsonPrimitive) ?: JsonNull
        "extensions" -> json.encodeToJsonElement(reg.extensions.values.sortedBy { it.name })
        "install" -> json.encodeToJsonElement(reg.install(File(p.str("apk")), (p["signingKey"] as? JsonPrimitive)?.takeIf { it.isString }?.content))
        "trust" -> { reg.trust(p.str("pkg")); json.encodeToJsonElement(reg.extensions.values.sortedBy { it.name }) }
        "uninstall" -> { reg.uninstall(p.str("pkg")); JsonNull }
        "popular" -> json.encodeToJsonElement(reg.catalogue(p).getPopularManga(p.page()).toDto())
        "latest" -> json.encodeToJsonElement(reg.catalogue(p).getLatestUpdates(p.page()).toDto())
        "search" -> {
            val source = reg.catalogue(p)
            json.encodeToJsonElement(source.getSearchManga(p.page(), p.str("query"), source.getFilterList()).toDto())
        }
        "details" -> {
            val update = reg.source(p).getMangaUpdate(mangaOf(p), emptyList(), fetchDetails = true, fetchChapters = false)
            json.encodeToJsonElement(update.manga.toDto())
        }
        "chapters" -> {
            val update = reg.source(p).getMangaUpdate(mangaOf(p), emptyList(), fetchDetails = false, fetchChapters = true)
            json.encodeToJsonElement(update.chapters.map { it.toDto() })
        }
        // Both at once: about the time of the slower one. Extensions refuse two calls at the same time
        // for one title, so asking for each separately means waiting for one after the other.
        "update" -> {
            val update = reg.source(p).getMangaUpdate(mangaOf(p), emptyList(), fetchDetails = true, fetchChapters = true)
            json.encodeToJsonElement(UpdateDto(update.manga.toDto(), update.chapters.map { it.toDto() }))
        }
        "pages" -> {
            val chapter = SChapter.create().apply { url = p.str("url"); name = ""; memo = p.memo() }
            json.encodeToJsonElement(reg.source(p).getPageList(chapter).map { PageDto(it.index, it.url, it.imageUrl) })
        }
        "webUrl" -> {
            // A title's or chapter's page on the site: `url` can be an ID only the extension understands.
            val source = reg.source(p) as? HttpSource ?: error("This source has no website")
            val chapter = (p["chapter"] as? JsonPrimitive)?.content == "true"
            JsonPrimitive(
                if (chapter) source.getChapterUrl(SChapter.create().apply { url = p.str("url"); name = p.str("title"); memo = p.memo() })
                else source.getMangaUrl(mangaOf(p)),
            )
        }
        "imageUrl" -> {
            // For pages whose image URL is resolved lazily from the page URL.
            val source = reg.source(p) as? HttpSource ?: error("Source can't resolve image URLs")
            JsonPrimitive(source.getImageUrl(Page(0, p.str("pageUrl"))))
        }
        "image" -> {
            // Fetches an image (cover or page) with the source's own client and headers and writes
            // it to `out`, so the bytes never go through JSON.
            val source = reg.source(p)
            val outFile = File(p.str("out"))
            outFile.parentFile?.mkdirs()
            // Android blocks plain http; these image servers answer on https too.
            val url = p.str("url").replaceFirst(Regex("^http://"), "https://")
            // A reader page's own URL comes along: some sources build the request from both.
            val pageUrl = (p["pageUrl"] as? JsonPrimitive)?.takeIf { it.isString }?.content.orEmpty()
            val response = if (source is HttpSource) {
                try {
                    source.getImage(Page(0, pageUrl, imageUrl = url))
                } catch (e: java.io.IOException) {
                    throw e
                } catch (e: Exception) {
                    // Covers come through here too, and some extensions' imageRequest only knows
                    // reader pages (MangaDex: IndexOutOfBounds). Fetch it the way Mihon fetches
                    // covers: the source's client and headers.
                    source.client.newCall(okhttp3.Request.Builder().url(url).headers(source.headers).build()).execute()
                }
            } else {
                Injekt.get<NetworkHelper>().client.newCall(okhttp3.Request.Builder().url(url).build()).execute()
            }
            response.use { r ->
                check(r.isSuccessful) { "HTTP ${r.code} for ${p.str("url")}" }
                val tmp = File(outFile.path + ".part")
                r.body.byteStream().use { input -> tmp.outputStream().use { input.copyTo(it) } }
                outFile.delete()
                check(tmp.renameTo(outFile)) { "Couldn't write $outFile" }
                json.encodeToJsonElement(ImageDto(outFile.path, r.header("Content-Type")))
            }
        }
        else -> error("Unknown method $method")
    }

/** One readable line: exception type (unless it's a plain error) and message, root cause last. */
fun describe(e: Throwable): String {
    val root = generateSequence(e) { it.cause }.last()
    fun one(t: Throwable): String {
        val name = t.javaClass.simpleName
        val msg = t.message
        return when {
            msg.isNullOrBlank() -> name
            t is IllegalStateException || t is IllegalArgumentException -> msg
            else -> "$name: $msg"
        }
    }
    return if (root === e) one(e) else "${one(e)} (caused by ${one(root)})"
}
