package app.kizuna.exthost

/*
 * Extension install/load for Kizuna's extension host. The APK handling (manifest metadata,
 * dex2jar, asset copying, class loading) is adapted from Suwayomi-Server's PackageTools.kt and
 * Extension.kt, which are licensed under MPL-2.0: https://mozilla.org/MPL/2.0/
 */

import android.content.pm.PackageInfo
import android.content.pm.Signature
import android.os.Bundle
import com.googlecode.d2j.dex.Dex2jar
import com.googlecode.d2j.reader.MultiDexFileReader
import com.googlecode.dex2jar.tools.BaksmaliBaseDexExceptionHandler
import eu.kanade.tachiyomi.source.Source
import eu.kanade.tachiyomi.source.SourceFactory
import eu.kanade.tachiyomi.source.online.HttpSource
import eu.kanade.tachiyomi.util.lang.Hash
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import net.dongliu.apk.parser.ApkFile
import net.dongliu.apk.parser.ApkParsers
import org.w3c.dom.Element
import org.w3c.dom.Node
import suwayomi.tachidesk.manga.impl.util.BytecodeEditor
import suwayomi.tachidesk.manga.impl.util.ChildFirstURLClassLoader
import xyz.nulldev.androidcompat.pm.InstalledPackage.Companion.toList
import xyz.nulldev.androidcompat.pm.toPackageInfo
import java.io.File
import java.net.URL
import java.net.URLClassLoader
import java.util.concurrent.ConcurrentHashMap
import java.util.zip.ZipEntry
import java.util.zip.ZipInputStream
import java.util.zip.ZipOutputStream
import javax.xml.parsers.DocumentBuilderFactory

private const val EXTENSION_FEATURE = "tachiyomi.extension"
private const val METADATA_SOURCE_CLASS = "tachiyomi.extension.class"
private const val METADATA_NSFW = "tachiyomi.extension.nsfw"
private const val METADATA_CONTENT_WARNING = "tachiyomix.contentWarning"
private const val LIB_VERSION_MIN = 1.3
private const val LIB_VERSION_MAX = 1.6

@Serializable
data class ExtensionInfo(
    val pkgName: String,
    val name: String,
    val versionName: String,
    val versionCode: Int,
    val lang: String,
    val nsfw: Boolean,
    val signatureHash: String?,
    val sources: List<SourceInfo>,
    /** False: signed by a key the user hasn't trusted, so installed but not loaded. */
    val trusted: Boolean = true,
    /** Why it couldn't be loaded (bad file, unsupported lib version, crash in its code). */
    val error: String? = null,
)

@Serializable
data class SourceInfo(
    /** Sent as a string: source ids are 64-bit and lose precision as JS numbers. */
    val id: String,
    val name: String,
    val lang: String,
    val supportsLatest: Boolean,
    val baseUrl: String?,
    val pkgName: String,
)

/**
 * Everything the host has loaded. Each extension lives in `<root>/<pkg>.jar` + `<pkg>.json`.
 *
 * Trust works like Mihon's (and Kizuna for Android's): an extension's code only runs if the
 * SHA-256 of its signing certificate is in the trusted-keys file. Repo JARs are jar-signed with
 * the same certificate as the APKs, and every entry has to verify against it. Installing from a
 * repo trusts the file when it's signed with the key the repo publishes (v2 `signingKey`); a
 * legacy repo (no key) is trusted on a package's first install only, so an update signed by a
 * different key never runs unasked. Anything else stays installed but unloaded until the user
 * taps Trust.
 */
class ExtensionRegistry(private val root: File) {
    private val json = Json { ignoreUnknownKeys = true }
    private val loaders = ConcurrentHashMap<String, URLClassLoader>()
    val extensions = ConcurrentHashMap<String, ExtensionInfo>()
    val sources = ConcurrentHashMap<Long, Source>()
    private val trustFile = File(root.parentFile, "trusted_keys.txt")
    private val trustedKeys: MutableSet<String> = ConcurrentHashMap.newKeySet()

    init {
        root.mkdirs()
    }

    private fun installed() = root.listFiles { f -> f.extension == "json" }.orEmpty().toList()

    private fun stored(pkg: String): StoredMeta = json.decodeFromString(File(root, "$pkg.json").readText())

    private fun trustKey(key: String) {
        if (trustedKeys.add(key.lowercase())) trustFile.writeText(trustedKeys.sorted().joinToString("\n", postfix = "\n"))
    }

    /** The signing key of an installed extension: its JAR's signature, or for an APK converted
     *  by dex2jar (whose JAR isn't signed) the APK's key, kept at install time. */
    private fun keyOf(jar: File, stored: StoredMeta): String? = jarSignatureHash(jar) ?: stored.signatureHash

    /** Loads every installed extension. Failures are kept in the list with their reason. */
    fun loadAll(): List<String> {
        if (trustFile.exists()) {
            trustedKeys += trustFile.readLines().map { it.trim().lowercase() }.filter { it.isNotEmpty() }
        } else {
            // First run with trust checks: what's already installed was installed by the user
            // before, so it stays working.
            installed().forEach { meta ->
                runCatching { keyOf(File(root, meta.nameWithoutExtension + ".jar"), stored(meta.nameWithoutExtension)) }
                    .getOrNull()?.let { trustedKeys += it.lowercase() }
            }
            trustFile.writeText(trustedKeys.sorted().joinToString("\n", postfix = "\n"))
        }
        val errors = mutableListOf<String>()
        installed().forEach { meta ->
            val pkg = meta.nameWithoutExtension
            runCatching { load(File(root, "$pkg.jar"), stored(pkg)) }.onFailure { e ->
                extensions[pkg] = failed(pkg, e.message ?: e.toString())
                errors += "$pkg: ${e.message}"
            }
        }
        return errors
    }

    /** Trusts [pkg]'s signing key (so every extension signed with it) and loads what it unlocks. */
    @Synchronized
    fun trust(pkg: String) {
        val key = keyOf(File(root, "$pkg.jar"), stored(pkg)) ?: error("This extension isn't signed, so it can't be trusted")
        trustKey(key)
        extensions.values.filter { !it.trusted && it.signatureHash == key }.forEach { ext ->
            unload(ext.pkgName)
            runCatching { load(File(root, "${ext.pkgName}.jar"), stored(ext.pkgName)) }
                .onFailure { extensions[ext.pkgName] = failed(ext.pkgName, it.message ?: it.toString()) }
        }
    }

    /** A list entry for an extension that couldn't be loaded. */
    private fun failed(pkg: String, reason: String): ExtensionInfo {
        val s = runCatching { stored(pkg) }.getOrNull()
        return ExtensionInfo(
            pkgName = pkg,
            name = s?.label?.removePrefix("Tachiyomi: ") ?: pkg,
            versionName = s?.versionName ?: "",
            versionCode = s?.versionCode ?: 0,
            lang = pkg.split('.').let { if (it.size >= 2) it[it.size - 2] else "" },
            nsfw = s?.nsfw ?: false,
            signatureHash = s?.signatureHash,
            sources = emptyList(),
            error = reason,
        )
    }

    /**
     * Installs (or updates) an extension from an APK or a prebuilt JAR. v2 repos (Keiyoushi)
     * publish JARs next to the APKs: compiled Java classes plus the manifest, so no dex2jar step.
     * Their minified code also doesn't survive dex2jar, so prefer the JAR when there is one.
     * The input file is not kept. [repoKey] is the signing key of the repo it came from, if the
     * repo publishes one.
     */
    @Synchronized
    fun install(apk: File, repoKey: String? = null): ExtensionInfo {
        val isJar = apk.extension.equals("jar", ignoreCase = true)
        val m = if (isJar) jarManifest(apk) else apkManifest(apk)
        val pkg = m.pkgName
        val hash = (if (isJar) jarSignatureHash(apk) else m.signatureHash)?.lowercase()
        if (hash != null) {
            val key = repoKey?.trim()?.lowercase()?.takeIf { it.isNotEmpty() }
            if (key == hash || (key == null && extensions[pkg] == null)) trustKey(hash)
        }
        require(EXTENSION_FEATURE in m.features) { "This file is not a Tachiyomi/Mihon extension" }
        val libVersion = m.versionName.substringBeforeLast('.').toDouble()
        require(libVersion in LIB_VERSION_MIN..LIB_VERSION_MAX) {
            "Extension lib $libVersion is not supported (only $LIB_VERSION_MIN to $LIB_VERSION_MAX)"
        }
        val sourceClass = requireNotNull(m.metaData[METADATA_SOURCE_CLASS]) { "No extension class in the manifest" }.trim()
        val nsfw = (m.metaData[METADATA_CONTENT_WARNING] ?: m.metaData[METADATA_NSFW])?.toIntOrNull() == 1
        val stored = StoredMeta(
            pkgName = pkg,
            label = m.label ?: pkg,
            versionName = m.versionName,
            versionCode = m.versionCode,
            nsfw = nsfw,
            signatureHash = hash,
            classNames = sourceClass.split(";").map { it.trim() }.filter { it.isNotEmpty() }
                .map { if (it.startsWith(".")) pkg + it else it },
        )

        unload(pkg)
        val jar = File(root, "$pkg.jar")
        val tmp = File(root, "$pkg.jar.part")
        tmp.delete()
        if (isJar) {
            apk.copyTo(tmp, overwrite = true) // as-is, like Suwayomi's Jar package path
        } else {
            dex2jar(apk, tmp)
            copyAssets(apk, tmp)
        }
        jar.delete()
        check(tmp.renameTo(jar)) { "Couldn't write $jar" }
        File(root, "$pkg.json").writeText(json.encodeToString(StoredMeta.serializer(), stored))
        return try {
            load(jar, stored)
        } catch (e: Throwable) {
            failed(pkg, e.message ?: e.toString()).also { extensions[pkg] = it }
        }
    }

    @Synchronized
    fun uninstall(pkg: String) {
        unload(pkg)
        File(root, "$pkg.jar").delete()
        File(root, "$pkg.json").delete()
    }

    private fun unload(pkg: String) {
        extensions.remove(pkg)?.sources?.forEach { sources.remove(it.id.toLong()) }
        loaders.remove(pkg)?.close()
    }

    private fun load(jar: File, stored: StoredMeta): ExtensionInfo {
        val key = keyOf(jar, stored)?.lowercase()
        if (key == null || key !in trustedKeys) {
            // Not trusted: list it, but don't run any of its code.
            val ext = ExtensionInfo(
                pkgName = stored.pkgName,
                name = stored.label.removePrefix("Tachiyomi: "),
                versionName = stored.versionName,
                versionCode = stored.versionCode,
                lang = stored.pkgName.split('.').let { if (it.size >= 2) it[it.size - 2] else "" },
                nsfw = stored.nsfw,
                signatureHash = key,
                sources = emptyList(),
                trusted = false,
            )
            extensions[stored.pkgName] = ext
            return ext
        }
        val loader = ChildFirstURLClassLoader(arrayOf<URL>(jar.toURI().toURL()))
        val loaded = stored.classNames.flatMap { className ->
            when (val instance = Class.forName(className, false, loader).getDeclaredConstructor().newInstance()) {
                is Source -> listOf(instance)
                is SourceFactory -> instance.createSources()
                else -> error("Unknown source class type ${instance.javaClass}")
            }
        }
        loaders[stored.pkgName] = loader
        val infos = loaded.map { s ->
            sources[s.id] = s
            SourceInfo(
                id = s.id.toString(),
                name = s.name,
                lang = s.lang,
                supportsLatest = s.supportsLatest,
                baseUrl = (s as? HttpSource)?.baseUrl,
                pkgName = stored.pkgName,
            )
        }
        val langs = infos.map { it.lang }.toSet()
        val ext = ExtensionInfo(
            pkgName = stored.pkgName,
            name = stored.label.removePrefix("Tachiyomi: "),
            versionName = stored.versionName,
            versionCode = stored.versionCode,
            lang = if (langs.size == 1) langs.first() else "all",
            nsfw = stored.nsfw,
            signatureHash = key,
            sources = infos,
        )
        extensions[stored.pkgName] = ext
        return ext
    }

    @Serializable
    private data class StoredMeta(
        val pkgName: String,
        val label: String,
        val versionName: String,
        val versionCode: Int,
        val nsfw: Boolean,
        val signatureHash: String?,
        val classNames: List<String>,
    )
}

// ---- APK helpers (from Suwayomi's PackageTools / Extension) ------------------------------

/** What install needs from an extension's AndroidManifest, from either package format. */
private class Manifest(
    val pkgName: String,
    val versionName: String,
    val versionCode: Int,
    val features: List<String>,
    val label: String?,
    val metaData: Map<String, String?>,
    val signatureHash: String?,
)

private fun apkManifest(apk: File): Manifest {
    val info = packageInfo(apk)
    val meta = info.applicationInfo.metaData
    return Manifest(
        pkgName = info.packageName,
        versionName = info.versionName,
        versionCode = info.versionCode,
        features = info.reqFeatures.orEmpty().map { it.name },
        label = info.applicationInfo.nonLocalizedLabel?.toString(),
        metaData = meta.keySet().associateWith { meta.getString(it) },
        signatureHash = signatureHash(info),
    )
}

/** Prebuilt JARs from v2 repos carry a plain-text AndroidManifest.xml (APKs use binary XML). */
private fun jarManifest(jar: File): Manifest {
    val xml = java.util.zip.ZipFile(jar).use { zip ->
        val entry = zip.getEntry("AndroidManifest.xml") ?: error("No AndroidManifest.xml in ${jar.name}")
        zip.getInputStream(entry).readBytes()
    }
    val doc = DocumentBuilderFactory.newInstance().newDocumentBuilder().parse(xml.inputStream())
    val root = doc.documentElement
    fun Element.android(name: String): String? = getAttribute("android:$name").ifEmpty { null }
    fun elements(tag: String) = doc.getElementsByTagName(tag).toList().map { it as Element }
    val app = elements("application").firstOrNull()
    return Manifest(
        pkgName = root.getAttribute("package").ifEmpty { error("No package name in the manifest") },
        versionName = root.android("versionName") ?: error("No versionName in the manifest"),
        versionCode = root.android("versionCode")?.toIntOrNull() ?: 0,
        features = elements("uses-feature").mapNotNull { it.android("name") },
        label = app?.android("label"),
        metaData = elements("meta-data").mapNotNull { e -> e.android("name")?.let { it to e.android("value") } }.toMap(),
        signatureHash = null,
    )
}

private fun packageInfo(apk: File): PackageInfo =
    ApkParsers.getMetaInfo(apk).toPackageInfo(apk).apply {
        ApkFile(apk).use { parsed ->
            val doc = DocumentBuilderFactory.newInstance().newDocumentBuilder()
                .parse(parsed.manifestXml.byteInputStream())
            applicationInfo.metaData = Bundle().apply {
                doc.getElementsByTagName("application").item(0)
                    ?.childNodes?.toList().orEmpty()
                    .filter { it.nodeType == Node.ELEMENT_NODE }
                    .map { it as Element }
                    .filter { it.tagName == "meta-data" }
                    .forEach {
                        putString(
                            it.attributes.getNamedItem("android:name").nodeValue,
                            it.attributes.getNamedItem("android:value")?.nodeValue,
                        )
                    }
            }
            signatures = parsed.apkSingers.flatMap { it.certificateMetas }.map { Signature(it.data) }.toTypedArray()
        }
    }

private fun signatureHash(info: PackageInfo): String? =
    info.signatures?.firstOrNull()?.let { Hash.sha256(it.toByteArray()) }

/**
 * SHA-256 of the certificate a jar-signed JAR is signed with (repo JARs are signed with the same
 * certificate as the APKs), or null when it isn't signed, isn't fully signed, has more than one
 * signer, or an entry doesn't match its signature. Every entry is read: the JDK only checks an
 * entry's digest once its bytes have been read.
 */
fun jarSignatureHash(jar: File): String? = runCatching {
    java.util.jar.JarFile(jar, true).use { jf ->
        var key: String? = null
        for (entry in jf.entries()) {
            if (entry.isDirectory) continue
            val name = entry.name.uppercase()
            // The signature files themselves (and the manifest's own entry) carry no signature.
            if (name.startsWith("META-INF/") && !name.substring(9).contains('/')) continue
            jf.getInputStream(entry).use { it.readAllBytes() } // throws SecurityException on a mismatch
            val signers = entry.codeSigners ?: return@use null
            if (signers.size != 1) return@use null
            val cert = signers[0].signerCertPath.certificates.firstOrNull() ?: return@use null
            val h = Hash.sha256(cert.encoded).lowercase()
            if (key == null) key = h else if (key != h) return@use null
        }
        key
    }
}.getOrNull()

private fun dex2jar(apk: File, jar: File) {
    val reader = MultiDexFileReader.open(apk.readBytes())
    val handler = BaksmaliBaseDexExceptionHandler()
    Dex2jar.from(reader)
        .withExceptionHandler(handler)
        .reUseReg(false)
        .topoLogicalSort()
        .skipDebug(true)
        .optimizeSynchronized(false)
        .printIR(false)
        .noCode(false)
        .skipExceptions(false)
        .dontSanitizeNames(true)
        .computeFrames(true)
        .to(jar.toPath())
    check(!handler.hasException()) { "dex2jar failed to convert the extension" }
    BytecodeEditor.fixAndroidClasses(jar.toPath())
}

/** Some extensions read bundled assets; copy the APK's `assets/` entries into the jar. */
private fun copyAssets(apk: File, jar: File) {
    val assets = mutableMapOf<String, ByteArray>()
    ZipInputStream(apk.inputStream()).use { zip ->
        generateSequence { zip.nextEntry }.forEach { e ->
            if (!e.isDirectory && e.name.startsWith("assets/")) assets[e.name] = zip.readBytes()
        }
    }
    if (assets.isEmpty()) return
    val out = File(jar.path + ".tmp")
    ZipInputStream(jar.inputStream()).use { zin ->
        ZipOutputStream(out.outputStream()).use { zout ->
            generateSequence { zin.nextEntry }.forEach { e ->
                if (!e.name.startsWith("META-INF/")) {
                    zout.putNextEntry(ZipEntry(e.name))
                    zin.copyTo(zout)
                    zout.closeEntry()
                }
            }
            assets.forEach { (name, bytes) ->
                zout.putNextEntry(ZipEntry(name)) // keeps "assets/..." like Suwayomi does
                zout.write(bytes)
                zout.closeEntry()
            }
        }
    }
    jar.delete()
    check(out.renameTo(jar)) { "Couldn't write $jar" }
}
