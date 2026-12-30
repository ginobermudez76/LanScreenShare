package com.lanscreenshare.lan_screen_share_client.input

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.GestureDescription
import android.graphics.Path
import android.view.accessibility.AccessibilityEvent
import java.util.concurrent.atomic.AtomicReference

/**
 * Strictly opt-in Android AccessibilityService for bounded incoming remote touch
 * gestures and global navigation actions (Back, Home, Recents), per ADR-007 § 3.1.
 */
class RemoteControlAccessibilityService : AccessibilityService() {
    companion object {
        private val activeInstance = AtomicReference<RemoteControlAccessibilityService?>(null)

        fun isEnabled(): Boolean = activeInstance.get() != null

        fun dispatchTap(x: Float, y: Float): Boolean {
            val service = activeInstance.get() ?: return false
            val path = Path().apply { moveTo(x, y) }
            val stroke = GestureDescription.StrokeDescription(path, 0L, 40L)
            return service.dispatchGesture(
                GestureDescription.Builder().addStroke(stroke).build(),
                null,
                null
            )
        }

        fun performNavigationAction(actionName: String): Boolean {
            val service = activeInstance.get() ?: return false
            val actionId = when (actionName) {
                "back" -> GLOBAL_ACTION_BACK
                "home" -> GLOBAL_ACTION_HOME
                "recents" -> GLOBAL_ACTION_RECENTS
                else -> return false
            }
            return service.performGlobalAction(actionId)
        }
    }

    override fun onServiceConnected() {
        super.onServiceConnected()
        activeInstance.set(this)
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {
        // Events are intentionally ignored; this service only dispatches opt-in gestures.
    }

    override fun onInterrupt() {
        // No persistent gesture state to tear down.
    }

    override fun onUnbind(intent: android.content.Intent?): Boolean {
        activeInstance.compareAndSet(this, null)
        return super.onUnbind(intent)
    }
}
