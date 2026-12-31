package minimal.browser.ui

import android.annotation.SuppressLint
import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.Typeface
import android.graphics.drawable.Drawable
import android.text.TextPaint
import android.text.TextUtils
import android.view.GestureDetector
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import minimal.browser.R
import minimal.browser.web.Segment
import kotlin.math.abs
import kotlin.math.max

/** A toolbar. */
@SuppressLint("ViewConstructor")
class BarView(private val activity: MainActivity, val bar: Bar) : ViewGroup(activity) {
    private val elements = bar.items.map { ElementView(activity, it) }

    /** Items for which there is no space. */
    var overflow: List<Item> = emptyList()
        private set

    init {
        setBackgroundColor(context.color(android.R.attr.colorBackground))
        elements.forEach { addView(it) }
    }

    fun update(state: State) = elements.forEach { it.update(state) }

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val width = MeasureSpec.getSize(widthSpec)
        val height = context.dp(bar.height)
        val widths = distribute(bar.items, width, { context.dp(natural(it)) }, { context.dp(it) })
        overflow = bar.items.filterIndexed { i, _ -> widths[i] == null }
        elements.forEachIndexed { i, view ->
            view.visibility = if (widths[i] == null) GONE else VISIBLE
            view.measure(MeasureSpec.makeMeasureSpec(widths[i] ?: 0, MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(height, MeasureSpec.EXACTLY))
        }
        setMeasuredDimension(width, height)
    }

    private fun natural(item: Item) = when (item.name) {
        Elements.SPACER -> 16
        Elements.SEPARATOR -> 9
        Elements.URL, Elements.TITLE -> 160
        else -> max(bar.height, 40)
    }

    override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {
        var x = 0
        for (view in elements) {
            if (view.visibility == GONE) continue
            // Elements follow the direction of reading.
            val left = if (layoutDirection == LAYOUT_DIRECTION_RTL) width - x - view.measuredWidth else x
            view.layout(left, 0, left + view.measuredWidth, height)
            x += view.measuredWidth
        }
    }
}

/** An element of a bar. */
@SuppressLint("ViewConstructor", "ClickableViewAccessibility")
class ElementView(private val activity: MainActivity, val item: Item) : View(activity) {
    private val element = Elements[item.name]
    private var appearance = Appearance(element.icon, description = "")
    private var state: State? = null
    private val paint = TextPaint(Paint.ANTI_ALIAS_FLAG)
    private val foreground = context.color(android.R.attr.textColorPrimary)
    private val secondary = context.color(android.R.attr.textColorSecondary)
    private val accent = context.color(android.R.attr.colorAccent)
    private val warning = context.color(android.R.attr.colorError)
    private val background = context.color(android.R.attr.colorBackground)
    private val decoration = item.name == Elements.SPACER || item.name == Elements.SEPARATOR
    private val box = RectF()

    init {
        if (decoration) {
            importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        } else {
            setBackgroundResource(context.resource(android.R.attr.selectableItemBackgroundBorderless))
            isClickable = true
            isLongClickable = true
            isFocusable = true
            setOnClickListener { run("tap") }
            setOnLongClickListener { run("long") }
            val detector = GestureDetector(context, object : GestureDetector.SimpleOnGestureListener() {
                override fun onFling(e1: MotionEvent?, e2: MotionEvent, vx: Float, vy: Float): Boolean {
                    val name = if (abs(vx) > abs(vy)) (if (vx < 0) "left" else "right") else (if (vy < 0) "up" else "down")
                    if (name !in item.gestures) return false
                    isPressed = false
                    cancelLongPress()
                    return run(name)
                }
            })
            setOnTouchListener { _, event -> detector.onTouchEvent(event) }
        }
    }

    private fun run(gesture: String): Boolean {
        val other = item.gestures[gesture]?.let { Elements[it] }
        when {
            other != null -> other.tap(activity, this)
            gesture == "tap" -> element.tap(activity, this)
            gesture == "long" -> (element.long ?: { activity.message(contentDescription.toString()) })(activity, this)
        }
        return true
    }

    /** Only shows the state, and does nothing. */
    var isPicture = false
        set(value) {
            field = value
            isClickable = !value
            isLongClickable = !value
            isFocusable = !value
            if (!value) return
            setBackground(null)
            setOnTouchListener(null)
            importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        }

    /** What it does at the moment. */
    val label get() = context.getString(if (appearance.label != 0) appearance.label else element.label)

    fun update(state: State) {
        this.state = state
        if (decoration) return
        appearance = element.appearance(activity, state)
        contentDescription = when (item.name) {
            Elements.TABS -> context.getString(R.string.tab_of, state.position + 1, state.count)
            Elements.URL -> "$label: ${state.url.take(1000)}"
            else -> appearance.description.ifEmpty { label }
        }
        tooltipText = null
        isEnabled = appearance.enabled
        invalidate()
    }

    private fun dp(value: Float) = value * resources.displayMetrics.density

    override fun onDraw(canvas: Canvas) {
        when (item.name) {
            Elements.SPACER -> Unit
            Elements.SEPARATOR -> {
                paint.color = secondary
                paint.alpha = 100
                canvas.drawRect(width / 2f - dp(.5f), height * .2f, width / 2f + dp(.5f), height * .8f, paint)
            }
            Elements.URL -> drawAddress(canvas)
            Elements.TITLE -> drawText(canvas, state?.tab?.title.orEmpty(), dp(8f), width - dp(8f))
            Elements.TABS -> drawTabs(canvas)
            else -> drawIcon(canvas)
        }
    }

    private val icons = HashMap<Int, Drawable>()

    /** Of our own, because colours would otherwise also change elsewhere. */
    private fun icon(id: Int) = icons.getOrPut(id) { context.getDrawable(id)!!.mutate() }

    private fun drawIcon(canvas: Canvas) {
        val icon = icon(appearance.icon)
        val half = dp(12f)
        val x = width / 2f
        val y = height / 2f
        val color = if (appearance.look == Look.MORE) accent else foreground
        icon.setBounds((x - half).toInt(), (y - half).toInt(), (x + half).toInt(), (y + half).toInt())
        icon.setTint(color)
        icon.alpha = if (!appearance.enabled) 90 else if (appearance.look == Look.OFF) 140 else 255
        icon.draw(canvas)
        if (appearance.look == Look.OFF) {
            paint.strokeCap = Paint.Cap.ROUND
            // The gap makes the stroke visible on any icon.
            for ((width, c) in listOf(5f to background, 2f to foreground)) {
                paint.strokeWidth = dp(width)
                paint.color = c
                if (c == foreground && !appearance.enabled) paint.alpha = 90
                canvas.drawLine(x - dp(10f), y - dp(10f), x + dp(10f), y + dp(10f), paint)
            }
        }
        val badge = appearance.badge ?: element.mark
        if (badge != null) {
            paint.typeface = Typeface.DEFAULT_BOLD
            paint.textSize = dp(10f)
            val w = paint.measureText(badge) + dp(6f)
            val right = minOf(x + dp(8f) + w, width.toFloat())
            box.set(right - w, y + dp(3f), right, y + dp(16f))
            paint.color = background
            canvas.drawRoundRect(box, dp(6f), dp(6f), paint)
            paint.color = if (appearance.badge != null) accent else color
            if (!appearance.enabled) paint.alpha = 90
            canvas.drawText(badge, box.left + dp(3f), box.bottom - dp(3f), paint)
            paint.typeface = Typeface.DEFAULT
        }
        if (appearance.dot) {
            paint.color = accent
            canvas.drawCircle(x + dp(11f), y - dp(11f), dp(3f), paint)
        }
    }

    private fun drawTabs(canvas: Canvas) {
        val state = state ?: return
        val text = if (state.count == 0) "0" else "${state.position + 1}/${state.count}"
        val private = state.tab?.isPrivate == true
        paint.typeface = Typeface.DEFAULT_BOLD
        paint.textSize = dp(13f)
        val w = max(paint.measureText(text) + dp(10f), dp(26f))
        val h = dp(24f)
        box.set((width - w) / 2, (height - h) / 2, (width + w) / 2, (height + h) / 2)
        paint.color = foreground
        paint.strokeWidth = dp(1.8f)
        // Private tabs are filled.
        paint.style = if (private) Paint.Style.FILL_AND_STROKE else Paint.Style.STROKE
        canvas.drawRoundRect(box, dp(6f), dp(6f), paint)
        paint.style = Paint.Style.FILL
        paint.color = if (private) background else foreground
        canvas.drawText(text, (width - paint.measureText(text)) / 2, height / 2f - (paint.ascent() + paint.descent()) / 2, paint)
        paint.typeface = Typeface.DEFAULT
    }

    private fun drawText(canvas: Canvas, text: String, left: Float, right: Float) {
        paint.textSize = 15 * resources.displayMetrics.density * resources.configuration.fontScale
        paint.color = foreground
        val shown = TextUtils.ellipsize(text, paint, right - left, TextUtils.TruncateAt.END).toString()
        canvas.drawText(shown, left, height / 2f - (paint.ascent() + paint.descent()) / 2, paint)
    }

    /** The host always, the rest as far as there is space. */
    private fun drawAddress(canvas: Canvas) {
        paint.color = secondary
        paint.alpha = 28
        val gap = height * .14f
        box.set(dp(3f), gap, width - dp(3f), height - gap)
        canvas.drawRoundRect(box, box.height() / 2, box.height() / 2, paint)

        val url = state?.url.orEmpty()
        val isPopup = state?.tab?.opener != null
        var left = box.left + dp(12f)
        val right = box.right - dp(12f)
        // An empty page that was opened by another one can have been filled by it.
        if (url.isEmpty() || url == Segment.BLANK && !isPopup) {
            paint.color = secondary
            paint.textSize = 15 * resources.displayMetrics.density * resources.configuration.fontScale
            canvas.save()
            canvas.clipRect(left, 0f, right, height.toFloat())
            canvas.drawText(context.getString(R.string.address_hint), left, height / 2f - (paint.ascent() + paint.descent()) / 2, paint)
            return canvas.restore()
        }
        val notice = state?.tab?.notice != null
        if (url.startsWith("http://") || notice) {
            val icon = icon(if (notice) R.drawable.ic_warning else R.drawable.ic_insecure)
            val size = dp(16f).toInt()
            icon.setBounds(left.toInt(), (height - size) / 2, left.toInt() + size, (height + size) / 2)
            icon.setTint(warning)
            icon.draw(canvas)
            left += size + dp(4f)
        }
        val shown = ShownAddress.of(url)
        paint.textSize = 15 * resources.displayMetrics.density * resources.configuration.fontScale
        val y = height / 2f - (paint.ascent() + paint.descent()) / 2
        val space = right - left
        val length = paint.measureText(shown.host)
        canvas.save()
        canvas.clipRect(left, 0f, right, height.toFloat())
        paint.color = foreground
        if (length > space) {
            // What counts is the end: "bank.example.evil.example" is not a bank.
            val fade = LinearGradient(0f, 0f, dp(24f), 0f, foreground and 0xffffff, foreground, Shader.TileMode.CLAMP)
            fade.setLocalMatrix(Matrix().apply { setTranslate(left, 0f) })
            paint.shader = fade
            canvas.drawText(shown.host, right - length, y, paint)
            paint.shader = null
        } else {
            canvas.drawText(shown.host, left, y, paint)
            paint.color = secondary
            canvas.drawText(TextUtils.ellipsize(shown.rest, paint, space - length, TextUtils.TruncateAt.END).toString(), left + length, y, paint)
        }
        canvas.restore()
    }
}
