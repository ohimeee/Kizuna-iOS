package app.kizuna.mihon

import android.net.Uri
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import java.io.File

/**
 * The SAF half of moving the old Kotlin Kizuna's downloads in (src-tauri/src/legacy_downloads.rs
 * decides what goes where). The old app kept read/write access to the folder the user picked, and
 * an update keeps the package's persisted permissions, so the tree URI from its settings still
 * opens. Nothing here changes the old folder.
 */
object LegacyDownloads {
    private val columns = arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE, Document.COLUMN_SIZE)

    private class Doc(val id: String, val name: String, val isDir: Boolean, val size: Long)

    private val ctx get() = LocalSource.ctx

    fun handle(method: String, p: JsonObject): JsonElement = when (method) {
        "legacyAccess" -> JsonPrimitive(hasAccess(tree(p)))
        "legacyList" -> list(tree(p))
        "legacyCopy" -> JsonPrimitive(copy(tree(p), p.str("id"), p["dir"]!!.jsonPrimitive.boolean, File(p.str("out"))))
        "legacyAdoptLocal" -> adoptLocal(tree(p))
        "legacySizes" -> tree(p).let { t -> buildJsonArray { for (id in p["ids"]!!.jsonArray) add(JsonPrimitive(children(t, id.jsonPrimitive.content).sumOf { it.size })) } }
        "freeSpace" -> JsonPrimitive(File(p.str("path")).apply { mkdirs() }.usableSpace)
        else -> error("Unknown method $method")
    }

    private fun JsonObject.str(key: String) = this[key]?.jsonPrimitive?.content ?: error("missing \"$key\"")

    /**
     * The tree URI itself. The old app saved its folder as a UniFile URI, which is the tree's
     * root document (`…/tree/<id>/document/<id>`), while the grant is on the tree (`…/tree/<id>`).
     */
    private fun tree(p: JsonObject): Uri {
        val uri = Uri.parse(p.str("tree"))
        return DocumentsContract.buildTreeDocumentUri(uri.authority, DocumentsContract.getTreeDocumentId(uri))
    }

    private fun hasAccess(tree: Uri): Boolean =
        ctx.contentResolver.persistedUriPermissions.any { it.uri == tree && it.isReadPermission }

    private fun children(tree: Uri, parentId: String): List<Doc> {
        val out = ArrayList<Doc>()
        ctx.contentResolver.query(DocumentsContract.buildChildDocumentsUriUsingTree(tree, parentId), columns, null, null, null)?.use { c ->
            while (c.moveToNext()) {
                val name = c.getString(1) ?: continue
                if (name.startsWith(".")) continue
                out += Doc(c.getString(0), name, c.getString(2) == Document.MIME_TYPE_DIR, if (c.isNull(3)) 0 else c.getLong(3))
            }
        }
        return out
    }

    /** The `downloads` folder: the picked folder itself, or its `downloads` child. */
    private fun downloadsId(tree: Uri): String? {
        val rootId = DocumentsContract.getTreeDocumentId(tree)
        val rootName = ctx.contentResolver.query(DocumentsContract.buildDocumentUriUsingTree(tree, rootId), arrayOf(Document.COLUMN_DISPLAY_NAME), null, null, null)
            ?.use { c -> if (c.moveToFirst()) c.getString(0) else null }
        if (rootName.equals("downloads", ignoreCase = true)) return rootId
        return children(tree, rootId).firstOrNull { it.isDir && it.name.equals("downloads", ignoreCase = true) }?.id
    }

    /** `{found, titles: [{source, title, entries: [{name, id, dir, size}]}]}` (folders: size 0, see legacySizes) */
    private fun list(tree: Uri): JsonElement {
        val downloads = downloadsId(tree) ?: return buildJsonObject { put("found", false); put("titles", buildJsonArray {}) }
        val titles = buildJsonArray {
            for (source in children(tree, downloads).filter { it.isDir }) {
                for (title in children(tree, source.id).filter { it.isDir }) {
                    val entries = buildJsonArray {
                        for (e in children(tree, title.id)) {
                            // A folder's size costs a query per folder: asked later, only for the matches.
                            val size = if (e.isDir) 0 else e.size
                            add(buildJsonObject { put("name", e.name); put("id", e.id); put("dir", e.isDir); put("size", size) })
                        }
                    }
                    add(buildJsonObject { put("source", source.name); put("title", title.name); put("entries", entries) })
                }
            }
        }
        return buildJsonObject { put("found", true); put("titles", titles) }
    }

    /** Copies a chapter (a file, or a folder's files) to `out`. Returns the bytes copied. */
    private fun copy(tree: Uri, id: String, dir: Boolean, out: File): Long {
        out.parentFile?.mkdirs()
        fun one(docId: String, to: File): Long =
            (ctx.contentResolver.openInputStream(DocumentsContract.buildDocumentUriUsingTree(tree, docId)) ?: error("Couldn't open ${to.name}"))
                .use { input -> to.outputStream().use { input.copyTo(it) } }
        if (!dir) return one(id, out)
        out.deleteRecursively()
        out.mkdirs()
        return children(tree, id).filter { !it.isDir }.sumOf { one(it.id, File(out, File(it.name).name)) }
    }

    /** Uses the old folder for the local source when none is chosen and it has a `local` folder. */
    private fun adoptLocal(tree: Uri): JsonElement {
        if (LocalSource.tree() != null) return JsonNull
        val rootId = DocumentsContract.getTreeDocumentId(tree)
        if (children(tree, rootId).none { it.isDir && it.name.equals("local", ignoreCase = true) }) return JsonNull
        LocalSource.setTree(tree)
        return LocalSource.folderName()?.let(::JsonPrimitive) ?: JsonNull
    }
}
