package minimal.browser.ui

import android.app.AlertDialog
import android.content.Context
import android.graphics.Typeface
import android.graphics.drawable.Drawable
import android.text.InputType
import android.text.TextUtils
import android.text.method.PasswordTransformationMethod
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.inputmethod.EditorInfo
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import minimal.browser.R

fun Context.dp(value: Int) = Math.round(value * resources.displayMetrics.density)

fun Context.resource(attribute: Int): Int = TypedValue().also { theme.resolveAttribute(attribute, it, true) }.resourceId

fun Context.color(attribute: Int): Int {
    val value = TypedValue()
    check(theme.resolveAttribute(attribute, value, true))
    return if (value.resourceId != 0) getColor(value.resourceId) else value.data
}

fun Context.tinted(icon: Int, attribute: Int = android.R.attr.textColorPrimary): Drawable =
    getDrawable(icon)!!.mutate().apply { setTint(color(attribute)) }

fun Context.column(build: LinearLayout.() -> Unit = {}) = LinearLayout(this).apply {
    orientation = LinearLayout.VERTICAL
    build()
}

fun Context.line(build: LinearLayout.() -> Unit = {}) = LinearLayout(this).apply {
    orientation = LinearLayout.HORIZONTAL
    gravity = Gravity.CENTER_VERTICAL
    build()
}

fun <V : View> LinearLayout.add(view: V, width: Int = MATCH_PARENT, height: Int = WRAP_CONTENT, weight: Float = 0f): V {
    addView(view, LinearLayout.LayoutParams(width, height, weight))
    return view
}

fun Context.label(text: CharSequence, size: Float = 16f, attribute: Int = android.R.attr.textColorPrimary) = TextView(this).apply {
    this.text = text
    textSize = size
    setTextColor(color(attribute))
}

fun Context.iconButton(icon: Int, label: Int, action: (View) -> Unit) = ImageView(this).apply {
    setImageDrawable(tinted(icon))
    scaleType = ImageView.ScaleType.CENTER
    contentDescription = context.getString(label)
    tooltipText = contentDescription
    setBackgroundResource(context.resource(android.R.attr.selectableItemBackgroundBorderless))
    minimumWidth = dp(48)
    minimumHeight = dp(48)
    setOnClickListener(action)
}

fun LinearLayout.heading(text: Int) = add(context.label(context.getString(text), 14f, android.R.attr.colorAccent).apply {
    typeface = Typeface.DEFAULT_BOLD
    setPadding(context.dp(16), context.dp(20), context.dp(16), context.dp(4))
    isAccessibilityHeading = true
})

fun LinearLayout.note(text: CharSequence) = add(context.label(text, 14f, android.R.attr.textColorSecondary).apply {
    setPadding(context.dp(16), context.dp(8), context.dp(16), context.dp(8))
})

/** A line of a list: icon, two texts and something at the end. */
class Row(context: Context, icon: View?, title: CharSequence, summary: CharSequence?, end: View? = null) : LinearLayout(context) {
    val title: TextView = context.label(title)
    val summary: TextView = context.label(summary ?: "", 13f, android.R.attr.textColorSecondary)

    init {
        orientation = HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        minimumHeight = context.dp(56)
        setPadding(context.dp(16), context.dp(6), context.dp(if (end == null) 16 else 4), context.dp(6))
        // Something of our own may be larger than usual icons, but its centre is at the same place.
        if (icon is ElementView) add(icon, context.dp(48), context.dp(40)).also {
            (it.layoutParams as LayoutParams).run { marginStart = context.dp(-12); marginEnd = context.dp(4) }
        } else if (icon != null) add(icon, context.dp(24), context.dp(24)).also {
            (it.layoutParams as LayoutParams).marginEnd = context.dp(16)
        }
        add(context.column {
            add(this@Row.title)
            if (summary != null) add(this@Row.summary)
        }, 0, WRAP_CONTENT, 1f)
        if (end != null) add(end, WRAP_CONTENT)
    }

    /** For lists in which all lines should have the same height. */
    fun single() = apply {
        for (view in listOf(title, summary)) {
            view.maxLines = 1
            view.ellipsize = TextUtils.TruncateAt.END
        }
    }

    fun onTap(action: (Row) -> Unit) = apply {
        setBackgroundResource(context.resource(android.R.attr.selectableItemBackground))
        setOnClickListener { action(this) }
    }
}

fun Context.picture(icon: Drawable) = ImageView(this).apply { setImageDrawable(icon) }

fun LinearLayout.row(title: CharSequence, summary: CharSequence? = null, icon: Drawable? = null, end: View? = null, action: ((Row) -> Unit)? = null): Row =
    row(title, summary, icon?.let { context.picture(it) }, end, action)

fun LinearLayout.row(title: CharSequence, summary: CharSequence?, icon: View?, end: View? = null, action: ((Row) -> Unit)? = null): Row =
    add(Row(context, icon, title, summary, end)).also { if (action != null) it.onTap(action) }

fun LinearLayout.toggle(title: Int, summary: Int?, checked: Boolean, action: (Boolean) -> Unit): Row {
    val switch = android.widget.Switch(context).apply {
        isChecked = checked
        isClickable = false
        isFocusable = false
        setPadding(0, 0, context.dp(12), 0)
    }
    return row(context.getString(title), summary?.let(context::getString), end = switch) {
        switch.toggle()
        action(switch.isChecked)
    }
}

fun Context.dialog(title: CharSequence?, build: AlertDialog.Builder.() -> Unit): AlertDialog =
    AlertDialog.Builder(this).setTitle(title).apply(build).show()

/** Lets the user choose one of several texts. */
fun Context.choose(title: CharSequence, options: List<CharSequence>, selected: Int, action: (Int) -> Unit) = dialog(title) {
    setSingleChoiceItems(options.toTypedArray(), selected) { dialog, which ->
        dialog.dismiss()
        action(which)
    }
    setNegativeButton(android.R.string.cancel, null)
}

fun Context.ask(question: CharSequence, yes: Int, details: CharSequence? = null, action: () -> Unit) = dialog(if (details != null) question else null) {
    setMessage(details ?: question)
    setNegativeButton(android.R.string.cancel, null)
    setPositiveButton(yes) { _, _ -> action() }
}

fun Context.field(text: String, hint: Int = 0, type: Int = InputType.TYPE_CLASS_TEXT) = EditText(this).apply {
    setText(text)
    if (hint != 0) setHint(hint)
    inputType = type
    // Keyboards must not learn from it.
    imeOptions = imeOptions or EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
}

/** A field for a password, which can be shown: looking at it is easier than entering it twice. */
class PasswordField(context: Context, text: String = "") : LinearLayout(context) {
    val field = context.field(text, type = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD)
    val text get() = field.text.toString()
    private val eye = context.iconButton(R.drawable.ic_show, R.string.show_password) { toggle() }

    init {
        gravity = Gravity.CENTER_VERTICAL
        add(field, 0, weight = 1f)
        add(eye, WRAP_CONTENT)
    }

    private fun toggle() {
        val hidden = field.transformationMethod != null
        // The type stays the same, so that keyboards still know what it is.
        val (from, to) = field.selectionStart to field.selectionEnd
        field.transformationMethod = if (hidden) null else PasswordTransformationMethod.getInstance()
        field.setSelection(from, to)
        eye.setImageDrawable(context.tinted(if (hidden) R.drawable.ic_hide else R.drawable.ic_show))
        eye.contentDescription = context.getString(if (hidden) R.string.hide_password else R.string.show_password)
        eye.tooltipText = eye.contentDescription
    }
}

/** A [view] with a [field] in it, and its name above. */
fun LinearLayout.labelled(name: Int, view: View, field: View = view): TextView {
    field.id = View.generateViewId()
    val label = add(context.label(context.getString(name), 13f, android.R.attr.textColorSecondary).apply {
        labelFor = field.id
        setPadding(context.dp(4), context.dp(12), context.dp(4), 0)
    })
    add(view)
    return label
}

fun Context.askText(title: CharSequence, text: String, type: Int = InputType.TYPE_CLASS_TEXT, hint: Int = 0, action: (String) -> Unit) = dialog(title) {
    val field = field(text, hint, type).apply { setSelection(length()) }
    setView(FrameLayout(context).apply {
        setPadding(dp(20), dp(8), dp(20), 0)
        addView(field, ViewGroup.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
    })
    setNegativeButton(android.R.string.cancel, null)
    setPositiveButton(android.R.string.ok) { _, _ -> action(field.text.toString()) }
}
