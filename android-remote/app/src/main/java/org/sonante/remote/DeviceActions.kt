package org.sonante.remote

import android.content.Context
import android.content.res.ColorStateList
import android.view.View
import android.view.ViewGroup
import android.widget.Button
import android.widget.LinearLayout

private fun Context.dp(value: Int): Int = (value * resources.displayMetrics.density).toInt()

/** The buttons of one saved device. The main one has its own line; all of them grow with the text. */
internal fun deviceActions(context: Context, current: Boolean, open: () -> Unit, edit: () -> Unit, remove: () -> Unit): View =
    LinearLayout(context).apply {
        orientation = LinearLayout.VERTICAL
        val whole = { LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT) }
        val half = { LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f) }
        addView(deviceButton(context, if (current) R.string.return_to_remote else R.string.connect_server, primary = true, action = open), whole())
        addView(LinearLayout(context).apply {
            orientation = LinearLayout.HORIZONTAL
            addView(deviceButton(context, R.string.edit_server, action = edit), half().apply { marginEnd = context.dp(3) })
            addView(deviceButton(context, R.string.remove_server, action = remove), half())
        }, whole())
    }

internal fun deviceButton(context: Context, label: Int, primary: Boolean = false, action: () -> Unit): Button = Button(context).apply {
    setText(label)
    textSize = if (primary) 14f else 12f
    minWidth = 0
    minimumHeight = context.dp(48)
    setPadding(context.dp(8), context.dp(8), context.dp(8), context.dp(8))
    setAllCaps(false)
    backgroundTintList = ColorStateList.valueOf(if (primary) 0xFFDFB749.toInt() else 0xFF303030.toInt())
    setTextColor(if (primary) 0xFF121212.toInt() else 0xFFF6F5F2.toInt())
    setOnClickListener { action() }
}
