package app.kizuna.beta.reader

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.BitmapRegionDecoder
import android.graphics.ImageDecoder
import android.graphics.Rect
import android.os.Build
import android.os.ParcelFileDescriptor
import java.io.File
import java.io.IOException

/**
 * One page file, decoded a strip at a time at about screen resolution, so a long webtoon page never
 * sits in memory whole. Not thread-safe: [ReaderController] runs one decode per page at a time.
 */
class PageImage(private val path: String) {
  val width: Int
  val height: Int
  /** JPEG can start decoding near any row; other formats decode from the top each time, so they
   *  get fewer, taller strips. */
  val cheapRegions: Boolean

  private var region: BitmapRegionDecoder? = null
  private var regionFailed = false

  init {
    val o = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeFile(path, o)
    if (o.outWidth <= 0 || o.outHeight <= 0) throw IOException("this image is damaged or in a format that isn't supported here")
    width = o.outWidth
    height = o.outHeight
    cheapRegions = o.outMimeType == "image/jpeg"
  }

  /** Rows [top, bottom) at 1/[sample] size. */
  fun decode(top: Int, bottom: Int, sample: Int): Bitmap {
    val rect = Rect(0, top, width, bottom)
    val r = openRegion()
    if (r != null) {
      // Straight to the GPU's memory: no second copy on the Java side.
      val b = regionOrNull(r, rect, sample, Bitmap.Config.HARDWARE) ?: regionOrNull(r, rect, sample, Bitmap.Config.ARGB_8888)
      if (b != null) return b
    }
    return decodeCropped(rect, sample)
  }

  /** The page without its plain borders. Has its own decoder, so it may run beside [decode]. */
  fun insideBorders(): Rect {
    var sample = 1
    while (width / sample > 160) sample *= 2
    val small = try {
      BitmapFactory.decodeFile(path, BitmapFactory.Options().apply { inSampleSize = sample })
    } catch (_: OutOfMemoryError) {
      null
    } ?: return Rect(0, 0, width, height)
    return CropBorders.find(small, width, height).also { small.recycle() }
  }

  private fun regionOrNull(r: BitmapRegionDecoder, rect: Rect, sample: Int, config: Bitmap.Config): Bitmap? = try {
    r.decodeRegion(rect, BitmapFactory.Options().apply { inSampleSize = sample; inPreferredConfig = config })
  } catch (_: IllegalArgumentException) {
    null
  }

  private fun openRegion(): BitmapRegionDecoder? {
    region?.let { return it }
    if (regionFailed) return null
    return try {
      val r = if (Build.VERSION.SDK_INT >= 31) {
        // A descriptor is read from as needed; opening by path copies the whole file into memory.
        ParcelFileDescriptor.open(File(path), ParcelFileDescriptor.MODE_READ_ONLY).use { BitmapRegionDecoder.newInstance(it) }
      } else {
        @Suppress("DEPRECATION")
        BitmapRegionDecoder.newInstance(path, false)
      }
      region = r
      r
    } catch (_: IOException) {
      regionFailed = true // GIF, AVIF on some versions
      null
    }
  }

  /** Formats without region decoding: the whole image is decoded and cut. */
  private fun decodeCropped(rect: Rect, sample: Int): Bitmap {
    if (Build.VERSION.SDK_INT < 28) throw IOException("this image format isn't supported here")
    return ImageDecoder.decodeBitmap(ImageDecoder.createSource(File(path))) { d, _, _ ->
      val w = maxOf(1, width / sample)
      val h = maxOf(1, height / sample)
      d.setTargetSize(w, h)
      val top = (rect.top / sample).coerceAtMost(h - 1)
      d.crop = Rect(0, top, w, (rect.bottom / sample).coerceIn(top + 1, h))
    }
  }

  /** Lets go of the open decoder; the next [decode] opens it again. */
  fun close() {
    region?.recycle()
    region = null
  }
}
