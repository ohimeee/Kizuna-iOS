package app.kizuna.beta.reader

import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import org.json.JSONObject

/** The app's theme (src/lib/theme/apply.ts): its Material roles as "#rrggbb", by their CSS names. */
fun readerColours(dark: Boolean, roles: JSONObject?): ColorScheme {
  val base = if (dark) darkColorScheme() else lightColorScheme()
  fun role(name: String, default: Color) = roles?.optString(name)?.takeIf { it.startsWith("#") }?.let(::colour) ?: default
  return base.copy(
    primary = role("primary", base.primary),
    onPrimary = role("on-primary", base.onPrimary),
    primaryContainer = role("primary-container", base.primaryContainer),
    onPrimaryContainer = role("on-primary-container", base.onPrimaryContainer),
    inversePrimary = role("inverse-primary", base.inversePrimary),
    secondaryContainer = role("secondary-container", base.secondaryContainer),
    onSecondaryContainer = role("on-secondary-container", base.onSecondaryContainer),
    surface = role("surface", base.surface),
    onSurface = role("on-surface", base.onSurface),
    onSurfaceVariant = role("on-surface-variant", base.onSurfaceVariant),
    surfaceContainer = role("surface-container", base.surfaceContainer),
    surfaceContainerHigh = role("surface-container-high", base.surfaceContainerHigh),
    surfaceContainerHighest = role("surface-container-highest", base.surfaceContainerHighest),
    outline = role("outline", base.outline),
    outlineVariant = role("outline-variant", base.outlineVariant),
  )
}

/** The bars' background: the page shows through a little, as in the web reader. */
internal val Bar: Color @Composable get() = MaterialTheme.colorScheme.surfaceContainer.copy(alpha = 0.92f)
internal val Ink: Color @Composable get() = MaterialTheme.colorScheme.onSurface
internal val Faint: Color @Composable get() = MaterialTheme.colorScheme.onSurfaceVariant

/** The loading circle in the theme's colour, in whichever of its shades shows on the page background. */
@Composable
internal fun Loading(session: ReaderSession, modifier: Modifier = Modifier) {
  val s = MaterialTheme.colorScheme
  CircularProgressIndicator(modifier, color = if (session.dark == (session.background != "white")) s.primary else s.inversePrimary)
}
