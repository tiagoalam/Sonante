package org.sonante.remote

import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.Canvas
import android.view.ContextThemeWrapper
import android.view.View
import android.view.ViewGroup
import android.widget.Button
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import java.util.Locale

@RunWith(AndroidJUnit4::class)
class DeviceActionsTest {
    private fun buttons(view: View): List<Button> = when (view) {
        is Button -> listOf(view)
        is ViewGroup -> (0 until view.childCount).flatMap { buttons(view.getChildAt(it)) }
        else -> emptyList()
    }

    /** Null when the whole text is inside the button and no word was split. */
    private fun problem(button: Button): String? {
        val layout = button.layout ?: return "sem texto"
        val text = button.text.toString()
        val room = button.height - button.compoundPaddingTop - button.compoundPaddingBottom
        val split = (0 until layout.lineCount - 1).any { !text[layout.getLineEnd(it) - 1].isWhitespace() }
        return when {
            layout.height > room -> "$text: ${layout.height} px de texto em $room"
            split -> "$text: palavra partida"
            else -> null
        }
    }

    @Test
    fun everyButtonShowsItsWholeTextOnNarrowScreensAndWithLargeFonts() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val base = instrumentation.targetContext
        val problems = mutableListOf<String>()
        instrumentation.runOnMainSync {
            for (language in listOf("pt-BR", "en")) for (screen in listOf(320, 360, 411)) for (font in listOf(1f, 1.3f, 2f)) for (current in listOf(true, false)) {
                val context = ContextThemeWrapper(base.createConfigurationContext(Configuration(base.resources.configuration).apply {
                    setLocale(Locale.forLanguageTag(language))
                    fontScale = font
                }), base.applicationInfo.theme)
                val row = deviceActions(context, current, {}, {}, {})
                // The screen and the card take 16 dp on each side.
                val width = ((screen - 64) * context.resources.displayMetrics.density).toInt()
                row.measure(View.MeasureSpec.makeMeasureSpec(width, View.MeasureSpec.EXACTLY), View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED))
                row.layout(0, 0, row.measuredWidth, row.measuredHeight)
                val shown = buttons(row)
                assertEquals(3, shown.size)
                shown.mapNotNull(::problem).forEach { problems += "$language ${screen}dp fonte $font conectado=$current: $it" }
                if (current && screen == 320) {
                    val image = Bitmap.createBitmap(row.width, row.height, Bitmap.Config.ARGB_8888).also { row.draw(Canvas(it)) }
                    java.io.File(base.cacheDir, "acoes-$language-$font.png").outputStream().use { image.compress(Bitmap.CompressFormat.PNG, 100, it) }
                }
            }
        }
        assertEquals(problems.joinToString("\n"), 0, problems.size)
    }
}
