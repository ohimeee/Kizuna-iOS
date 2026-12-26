package app.kizuna.mihon

import android.app.Application
import android.content.Context
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.os.Build
import android.util.Log
import dalvik.system.DelegateLastClassLoader
import dalvik.system.PathClassLoader
import eu.kanade.tachiyomi.network.JavaScriptEngine
import eu.kanade.tachiyomi.network.NetworkHelper
import eu.kanade.tachiyomi.source.Source
import eu.kanade.tachiyomi.source.SourceFactory
import eu.kanade.tachiyomi.source.online.HttpSource
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.protobuf.ProtoBuf
import nl.adaptivity.xmlutil.serialization.XML
import uy.kohesive.injekt.Injekt
import uy.kohesive.injekt.api.InjektScope
import uy.kohesive.injekt.api.addSingleton
import uy.kohesive.injekt.api.addSingletonFactory
import uy.kohesive.injekt.registry.default.DefaultRegistrar
import java.io.File
import java.security.MessageDigest
import java.util.concurrent.ConcurrentHashMap

/**
 * Mihon extension APKs loaded in-process, the way Mihon's ExtensionLoader does it: the APK in
 * app-private storage, read-only, a child-first class loader whose parent is the app's, so the
 * extension links against the eu.kanade.tachiyomi classes bundled here. No JVM, no engine download.
 */
object MihonExtensions {
    @Volatile private var injektReady = false
    @Volatile private var registry: ExtensionRegistry? = null

    @Synchronized
    fun initInjekt(app: Application) {
        if (injektReady) return
        Injekt = InjektScope(DefaultRegistrar())
        Injekt.addSingleton<Application>(app)
        Injekt.addSingleton<Context>(app)
        Injekt.addSingletonFactory { NetworkHelper(app) }
        Injekt.addSingletonFactory { JavaScriptEngine(app) }
        Injekt.addSingletonFactory { Json { ignoreUnknownKeys = true; explicitNulls = false } }
        Injekt.addSingletonFactory<ProtoBuf> { ProtoBuf }
        Injekt.addSingletonFactory { XML { } }
        injektReady = true
    }

    /** The installed extensions, loaded on first use (shared by the UI plugin and background work). */
    @Synchronized
    fun registry(context: Context): ExtensionRegistry {
        registry?.let { return it }
        val app = context.applicationContext as Application
        initInjekt(app)
        val r = ExtensionRegistry(app, File(app.filesDir, "mihon/extensions"))
        r.loadAll().forEach { Log.w(TAG, "not loaded: $it") }
        registry = r
        return r
    }

    const val TAG = "KizunaMihon"
}

private const val EXTENSION_FEATURE = "tachiyomi.extension"
private const val METADATA_SOURCE_CLASS = "tachiyomi.extension.class"
private const val METADATA_NSFW = "tachiyomi.extension.nsfw"
private const val METADATA_CONTENT_WARNING = "tachiyomix.contentWarning"
private const val LIB_VERSION_MIN = 1.4
private const val LIB_VERSION_MAX = 1.6

/** Same shape as the desktop ext-host's (src-tauri/src/manga/mod.rs `InstalledExtension`). */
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
 * Installed extensions: `<root>/<pkg>.apk`, loaded at startup.
 *
 * Trust works like Mihon's: an extension's code only runs if the SHA-256 of its signing
 * certificate is in the trusted-keys file. Installing from a repo trusts the APK when it's signed
 * with the key the repo publishes (v2 `signingKey`); a legacy repo (no key) is trusted on a
 * package's first install only, so an update signed by a different key never runs unasked.
 * Anything else stays installed but unloaded until the user taps Trust.
 */
class ExtensionRegistry(private val context: Context, private val root: File) {
    val extensions = ConcurrentHashMap<String, ExtensionInfo>()
    val sources = ConcurrentHashMap<Long, Source>()
    private val trustFile = File(root.parentFile, "trusted_keys.txt")
    private val trustedKeys: MutableSet<String> = ConcurrentHashMap.newKeySet()

    init {
        root.mkdirs()
    }

    private fun apks() = root.listFiles { f -> f.extension == "apk" }.orEmpty().toList()

    private fun readTrust() {
        trustedKeys.clear()
        trustedKeys += trustFile.readLines().map { it.trim().lowercase() }.filter { it.isNotEmpty() }
    }

    private fun trustKey(key: String) {
        if (trustedKeys.add(key.lowercase())) trustFile.writeText(trustedKeys.sorted().joinToString("\n", postfix = "\n"))
    }

    /** Loads every installed extension. Failures are kept in the list with their reason. */
    fun loadAll(): List<String> {
        if (trustFile.exists()) {
            readTrust()
        } else {
            // First run with trust checks: what's already installed was installed by the user
            // before, so it stays working.
            apks().forEach { apk -> runCatching { signatureHash(packageInfo(apk)) }.getOrNull()?.let(trustedKeys::add) }
            trustFile.writeText(trustedKeys.sorted().joinToString("\n", postfix = "\n"))
        }
        return apks().mapNotNull { apk ->
            runCatching { load(apk) }.exceptionOrNull()?.let { e ->
                val pkg = apk.nameWithoutExtension
                extensions[pkg] = failed(apk, describe(e))
                "$pkg: ${e.message}"
            }
        }
    }

    /**
     * Installs (or updates) an extension from a downloaded APK. The input file is not kept.
     * [repoKey] is the signing key of the repo it came from, if the repo publishes one.
     */
    @Synchronized
    fun install(download: File, repoKey: String?): ExtensionInfo {
        val info = packageInfo(download)
        val pkg = info.packageName
        val hash = signatureHash(info)
        val previous = extensions[pkg]
        if (hash != null) {
            val key = repoKey?.trim()?.lowercase()?.takeIf { it.isNotEmpty() }
            if (key == hash || (key == null && previous == null)) trustKey(hash)
        }
        unload(pkg)
        val apk = File(root, "$pkg.apk")
        if (apk.exists()) {
            apk.setWritable(true)
            apk.delete()
        }
        download.copyTo(apk)
        return try {
            load(apk)
        } catch (e: Throwable) {
            apk.setWritable(true)
            apk.delete()
            throw e
        }
    }

    /** Trusts [pkg]'s signing key (so every extension signed with it) and loads what it unlocks. */
    @Synchronized
    fun trust(pkg: String) {
        val apk = File(root, "$pkg.apk")
        val hash = signatureHash(packageInfo(apk)) ?: error("This extension isn't signed, so it can't be trusted")
        trustKey(hash)
        extensions.values.filter { !it.trusted && it.signatureHash == hash }.forEach { ext ->
            val file = File(root, "${ext.pkgName}.apk")
            unload(ext.pkgName)
            runCatching { load(file) }.onFailure { extensions[ext.pkgName] = failed(file, describe(it)) }
        }
    }

    @Synchronized
    fun uninstall(pkg: String) {
        unload(pkg)
        File(root, "$pkg.apk").apply { setWritable(true); delete() }
    }

    private fun unload(pkg: String) {
        extensions.remove(pkg)?.sources?.forEach { sources.remove(it.id.toLong()) }
    }

    /** A list entry for an APK that couldn't be loaded: whatever can still be read from it. */
    private fun failed(apk: File, reason: String): ExtensionInfo {
        val info = runCatching { packageInfo(apk) }.getOrNull()
        val pkg = info?.packageName ?: apk.nameWithoutExtension
        return ExtensionInfo(
            pkgName = pkg,
            name = info?.applicationInfo?.loadLabel(context.packageManager)?.toString()?.removePrefix("Tachiyomi: ") ?: pkg,
            versionName = info?.versionName ?: "",
            versionCode = info?.let { versionCode(it) } ?: 0,
            lang = langOf(pkg),
            nsfw = false,
            signatureHash = info?.let { signatureHash(it) },
            sources = emptyList(),
            error = reason,
        )
    }

    /** `eu.kanade.tachiyomi.extension.en.mangadex` → `en`. */
    private fun langOf(pkg: String) = pkg.split('.').let { if (it.size >= 2) it[it.size - 2] else "" }

    @Suppress("DEPRECATION")
    private fun versionCode(info: PackageInfo) = if (Build.VERSION.SDK_INT >= 28) info.longVersionCode.toInt() else info.versionCode

    @Suppress("DEPRECATION")
    private fun packageInfo(apk: File): PackageInfo {
        val flags = PackageManager.GET_CONFIGURATIONS or PackageManager.GET_META_DATA or
            (if (Build.VERSION.SDK_INT >= 28) PackageManager.GET_SIGNING_CERTIFICATES else PackageManager.GET_SIGNATURES)
        val info = context.packageManager.getPackageArchiveInfo(apk.absolutePath, flags)
            ?: error("This file is not an Android package")
        info.applicationInfo!!.apply { sourceDir = apk.absolutePath; publicSourceDir = apk.absolutePath }
        return info
    }

    private fun load(apk: File): ExtensionInfo {
        apk.setReadOnly() // Android 14+ refuses to load writable dex files
        val info = packageInfo(apk)
        val pkg = info.packageName
        require(info.reqFeatures.orEmpty().any { it.name == EXTENSION_FEATURE }) { "This file is not a Tachiyomi/Mihon extension" }
        val versionName = info.versionName ?: error("No version in the extension")
        val lib = versionName.substringBeforeLast('.').toDouble()
        require(lib in LIB_VERSION_MIN..LIB_VERSION_MAX) {
            "Extension lib $lib is not supported (only $LIB_VERSION_MIN to $LIB_VERSION_MAX)"
        }
        val appInfo = info.applicationInfo!!
        val label = appInfo.loadLabel(context.packageManager).toString().removePrefix("Tachiyomi: ")
        val hash = signatureHash(info)
        if (hash == null || hash !in trustedKeys) {
            // Not trusted: list it, but don't run any of its code.
            val ext = ExtensionInfo(pkg, label, versionName, versionCode(info), langOf(pkg), false, hash, emptyList(), trusted = false)
            extensions[pkg] = ext
            return ext
        }
        val meta = appInfo.metaData ?: error("No extension metadata")
        val classNames = requireNotNull(meta.getString(METADATA_SOURCE_CLASS)) { "No extension class in the manifest" }
            .split(";").map { it.trim() }.filter { it.isNotEmpty() }
            .map { if (it.startsWith(".")) pkg + it else it }
        @Suppress("DEPRECATION")
        val nsfw = (meta.get(METADATA_CONTENT_WARNING) ?: meta.get(METADATA_NSFW))?.toString()?.toIntOrNull() == 1
        val loader = if (Build.VERSION.SDK_INT >= 27) {
            DelegateLastClassLoader(apk.absolutePath, null, context.classLoader)
        } else {
            PathClassLoader(apk.absolutePath, null, context.classLoader)
        }
        val loaded = classNames.flatMap { cls ->
            when (val obj = Class.forName(cls, false, loader).getDeclaredConstructor().newInstance()) {
                is Source -> listOf(obj)
                is SourceFactory -> obj.createSources()
                else -> error("Unknown source class type ${obj.javaClass}")
            }
        }
        val infos = loaded.map { s ->
            sources[s.id] = s
            SourceInfo(s.id.toString(), s.name, s.lang, s.supportsLatest, (s as? HttpSource)?.baseUrl, pkg)
        }
        val langs = infos.map { it.lang }.toSet()
        val ext = ExtensionInfo(
            pkgName = pkg,
            name = label,
            versionName = versionName,
            versionCode = versionCode(info),
            lang = if (langs.size == 1) langs.first() else "all",
            nsfw = nsfw,
            signatureHash = hash,
            sources = infos,
        )
        extensions[pkg] = ext
        return ext
    }

    @Suppress("DEPRECATION")
    private fun signatureHash(info: PackageInfo): String? {
        val sig = if (Build.VERSION.SDK_INT >= 28) {
            info.signingInfo?.apkContentsSigners?.firstOrNull()
        } else {
            info.signatures?.firstOrNull()
        } ?: return null
        return MessageDigest.getInstance("SHA-256").digest(sig.toByteArray()).joinToString("") { "%02x".format(it) }
    }
}
