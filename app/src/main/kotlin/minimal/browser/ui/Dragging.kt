package minimal.browser.ui

import android.annotation.SuppressLint
import android.graphics.Rect
import android.graphics.drawable.ColorDrawable
import android.view.DragEvent
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.widget.LinearLayout
import kotlin.math.hypot

/** Drags a view, which stands for `what`, to one of the places made by [dropPlaces]. */
fun View.startDragging(what: Any) {
    performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
    startDragAndDrop(null, View.DragShadowBuilder(this), what, View.DRAG_FLAG_OPAQUE)
}

/** Moving this drags `view`. A tap is still a tap, for those who cannot drag. */
@SuppressLint("ClickableViewAccessibility")
fun View.dragHandle(view: View, what: Any) {
    val slop = ViewConfiguration.get(context).scaledTouchSlop
    var x = 0f
    var y = 0f
    setOnTouchListener { _, event ->
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                x = event.x
                y = event.y
                // Otherwise, the list scrolls.
                parent.requestDisallowInterceptTouchEvent(true)
            }
            MotionEvent.ACTION_MOVE -> if (hypot(event.x - x, event.y - y) > slop) {
                x = Float.NaN
                view.startDragging(what)
            }
        }
        false
    }
}

/**
 * Lets things be dropped between the views of a group, and shows where.
 *
 * @param targets the views in question, in order. Others in the group are headings and the like.
 * @param takes whether the target takes the thing into itself, if it is dropped on its middle.
 * @param drop gets the thing with the index of the target behind it, or the target that takes it.
 */
fun <T : Any> LinearLayout.dropPlaces(type: Class<T>, targets: List<View>, takes: (View, T) -> Boolean = { _, _ -> false }, drop: (T, Int, View?) -> Unit) {
    // If the content changes while something is dragged.
    overlay.clear()
    setOnDragListener(DropPlaces(this, type, targets, takes, drop))
}

private class DropPlaces<T : Any>(
    private val group: LinearLayout, private val type: Class<T>, private val targets: List<View>,
    private val takes: (View, T) -> Boolean, private val drop: (T, Int, View?) -> Unit,
) : View.OnDragListener {
    private val vertical = group.orientation == LinearLayout.VERTICAL
    private val mark = ColorDrawable()
    private val scroller get() = group.parent as? View
    /** Where the finger is, `NaN` if not here. */
    private var at = Float.NaN
    private var what: T? = null

    override fun onDrag(view: View, event: DragEvent): Boolean {
        when (event.action) {
            DragEvent.ACTION_DRAG_STARTED -> return type.isInstance(event.localState)
            DragEvent.ACTION_DRAG_LOCATION -> {
                what = type.cast(event.localState)
                at = if (vertical) event.y else event.x
                show()
                group.removeCallbacks(scroll)
                group.postOnAnimation(scroll)
            }
            DragEvent.ACTION_DRAG_EXITED, DragEvent.ACTION_DRAG_ENDED -> hide()
            DragEvent.ACTION_DROP -> {
                at = if (vertical) event.y else event.x
                val what = type.cast(event.localState) ?: return false
                val into = into(what)
                val index = index()
                hide()
                drop(what, index, into)
            }
        }
        return true
    }

    private fun hide() {
        at = Float.NaN
        group.overlay.remove(mark)
    }

    private val rightToLeft get() = !vertical && group.layoutDirection == View.LAYOUT_DIRECTION_RTL

    private fun into(what: T) = targets.firstOrNull { t ->
        val (start, end) = if (vertical) t.top to t.bottom else t.left to t.right
        val edge = (end - start) / 4
        at > start + edge && at < end - edge && takes(t, what)
    }

    /** Of the first target behind the finger. */
    private fun index() = targets.count { t ->
        val middle = if (vertical) (t.top + t.bottom) / 2f else (t.left + t.right) / 2f
        if (rightToLeft) middle > at else middle < at
    }

    private fun show() {
        val what = what ?: return
        val into = into(what)
        val accent = group.context.color(android.R.attr.colorAccent)
        val bounds = Rect()
        if (into != null) {
            mark.color = accent and 0xffffff or 0x50000000
            bounds.set(into.left, into.top, into.right, into.bottom)
        } else {
            mark.color = accent
            val index = index()
            val before = targets.getOrNull(index - 1)
            val after = targets.getOrNull(index)
            val half = group.context.dp(2)
            if (vertical) {
                val y = after?.top ?: before?.bottom ?: 0
                bounds.set(0, y - half, group.width, y + half)
            } else {
                val x = if (rightToLeft) after?.right ?: before?.left ?: group.width else after?.left ?: before?.right ?: 0
                bounds.set(x - half, 0, x + half, group.height)
            }
        }
        mark.bounds = bounds
        group.overlay.remove(mark)
        group.overlay.add(mark)
    }

    /** As long as the finger is near the edge of a list that does not fit on the screen. */
    private val scroll = object : Runnable {
        override fun run() {
            if (at.isNaN() || !group.isAttachedToWindow) return
            step()
            group.postOnAnimation(this)
        }
    }

    private fun step() {
        val scroller = scroller ?: return
        val edge = group.context.dp(48)
        val offset = if (vertical) scroller.scrollY else scroller.scrollX
        val position = at - offset
        val size = if (vertical) scroller.height else scroller.width
        val step = group.context.dp(8) * if (position < edge) -1 else if (position > size - edge) 1 else 0
        if (step != 0 && (if (vertical) scroller.canScrollVertically(step) else scroller.canScrollHorizontally(step))) {
            if (vertical) scroller.scrollBy(0, step) else scroller.scrollBy(step, 0)
            at += (if (vertical) scroller.scrollY else scroller.scrollX) - offset
            show()
        }
    }
}

/** The position something gets that was at `from` and is dropped in front of `index`. */
fun moved(from: Int, index: Int) = if (index > from) index - 1 else index
