package com.tauri_app.qomicex_launcher

import android.app.Activity
import android.graphics.Color
import android.graphics.PixelFormat
import android.os.Handler
import android.os.Looper
import android.os.RemoteException
import android.os.SystemClock
import android.util.Log
import android.view.Gravity
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.TextView
import com.tauri_app.qomicex_launcher.overlay.GameOverlayHost
import com.tauri_app.qomicex_launcher.overlay.GameTextInputSink
import com.tauri_app.qomicex_launcher.overlay.GamepadInput
import com.tauri_app.qomicex_launcher.overlay.GyroInput
import com.tauri_app.qomicex_launcher.overlay.MouseControlMode
import com.tauri_app.qomicex_launcher.overlay.OverlayComponents
import com.tauri_app.qomicex_launcher.overlay.TouchGestureMode
import com.tauri_app.qomicex_launcher.overlay.OverlaySettings
import com.tauri_app.qomicex_launcher.overlay.OverlayTheme
import com.tauri_app.qomicex_launcher.overlay.VirtualControllerSink
import java.lang.ref.WeakReference
import kotlin.math.hypot

/**
 * 主进程侧的全屏游戏覆盖层：Surface 经 AIDL 交给 :game 的 GameService，
 * 输入经同一通道转发；悬浮球与可注入的悬浮菜单叠在游戏画面之上。
 */
object GameSurfaceOverlay {
    private val main = Handler(Looper.getMainLooper())
    private var activityRef: WeakReference<Activity>? = null
    private var root: FrameLayout? = null
    private var surfaceView: View? = null
    private var overlayHost: GameOverlayHost? = null
    private var hiddenChildren = mutableListOf<Pair<View, Int>>()
    private var serviceRef: IGameService? = null
    private var settingsRef: OverlaySettings? = null
    private var settingsListener: ((String) -> Unit)? = null
    private var gyroInput: GyroInput? = null
    private var gamepadInput: GamepadInput? = null
    private var previousSoftInputMode: Int? = null
    private var resumeButton: View? = null
    private val pressedKeyboardKeys = mutableSetOf<Int>()

    @Volatile
    private var windowWidth = 0
    @Volatile
    private var windowHeight = 0
    @Volatile
    private var inputErrorLogged = false
    @Volatile
    private var grabbing = false
    @Volatile
    private var activityResumed = true
    @Volatile
    private var menuOpen = false
    @Volatile
    private var suspended = false
        set(value) {
            field = value
            (activityRef?.get() as? MainActivity)?.setLauncherVisible(root == null || value)
        }
    @Volatile
    private var surfaceActive = false

    private var cursorX = 0f
    private var cursorY = 0f
    private var hasCursor = false
    private var lastExternalMouseX = 0f
    private var lastExternalMouseY = 0f
    private var hasExternalMouse = false
    private var activeTouchPointerId = -1
    private var touchDownX = 0f
    private var touchDownY = 0f
    private var touchLastX = 0f
    private var touchLastY = 0f
    private var touchDownTime = 0L
    private var touchMoved = false
    private var touchMousePressed = false
    private var activeMouseButton = -1

    fun install(activity: Activity) {
        activityRef = WeakReference(activity)
        (activity as? MainActivity)?.setLauncherVisible(root == null || suspended)
    }

    private fun sdlTexture(activity: Activity, service: IGameService): View {
        return android.view.TextureView(activity).apply {
            surfaceTextureListener = object : android.view.TextureView.SurfaceTextureListener {
                private var output: android.view.Surface? = null

                override fun onSurfaceTextureAvailable(texture: android.graphics.SurfaceTexture, w: Int, h: Int) {
                    if (!surfaceActive) return
                    val surface = android.view.Surface(texture)
                    output = surface
                    call("setSurface") { service.setSurface(surface) }
                    onSurfaceTextureSizeChanged(texture, w, h)
                }

                override fun onSurfaceTextureSizeChanged(texture: android.graphics.SurfaceTexture, w: Int, h: Int) {
                    windowWidth = w
                    windowHeight = h
                    if (surfaceActive) call("surfaceChanged") { service.surfaceChanged(w, h) }
                }

                override fun onSurfaceTextureDestroyed(texture: android.graphics.SurfaceTexture): Boolean {
                    if (surfaceActive) call("surfaceDestroyed") { service.surfaceDestroyed() }
                    output?.release()
                    output = null
                    windowWidth = 0
                    windowHeight = 0
                    return true
                }

                override fun onSurfaceTextureUpdated(texture: android.graphics.SurfaceTexture) = Unit
            }
        }
    }

    fun show(service: IGameService, useSdlTexture: Boolean = false) {
        val activity = activityRef?.get()
        if (activity == null) {
            Log.w(TAG, "覆盖层未安装或 Activity 已回收，跳过 Surface")
            return
        }
        main.post {
            if (root != null) return@post
            val parent = activity.findViewById<ViewGroup>(android.R.id.content)
            if (parent == null) {
                Log.w(TAG, "找不到 Activity 内容视图，跳过覆盖层")
                return@post
            }
            val container = FrameLayout(activity).apply {
                setBackgroundColor(Color.TRANSPARENT)
            }
            val gameSurface = if (useSdlTexture) sdlTexture(activity, service) else SurfaceView(activity)
            if (gameSurface is SurfaceView) {
            gameSurface.holder.setFormat(PixelFormat.OPAQUE)
            gameSurface.holder.addCallback(object : SurfaceHolder.Callback {
                override fun surfaceCreated(holder: SurfaceHolder) {
                    if (!surfaceActive) return
                    call("setSurface") {
                        if (!service.setSurface(holder.surface)) {
                            Log.w(TAG, "GameService.setSurface 返回 false")
                        }
                    }
                }

                override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
                    windowWidth = width
                    windowHeight = height
                    if (!surfaceActive) return
                    call("surfaceChanged") { service.surfaceChanged(width, height) }
                }

                override fun surfaceDestroyed(holder: SurfaceHolder) {
                    windowWidth = 0
                    windowHeight = 0
                    if (!surfaceActive) return
                    call("surfaceDestroyed") { service.surfaceDestroyed() }
                }
            })
            }
            gameSurface.setOnTouchListener { touched, event ->
                handleTouch(service, touched, event)
            }
            container.addView(
                gameSurface,
                FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT,
                ),
            )

            val settings = OverlaySettings.get(activity)
            val gyro = GyroInput(activity) { dx, dy -> handleGyroRotate(dx, dy) }
            val gamepad = GamepadInput(settings, object : GamepadInput.Listener {
                override fun sendKey(key: Int, action: Int) {
                    val current = serviceRef ?: return
                    sendInput("gamepadKey") { current.sendKey(key, 0, action, 0) }
                }

                override fun sendMouseButton(button: Int, action: Int) {
                    val current = serviceRef ?: return
                    sendInput("gamepadMouse") { current.sendMouseButton(button, action, 0) }
                }

                override fun sendScroll(dx: Double, dy: Double) {
                    val current = serviceRef ?: return
                    sendInput("gamepadScroll") { current.sendScroll(dx, dy) }
                }

                override fun sendRelativeMove(dx: Float, dy: Float) {
                    val current = serviceRef ?: return
                    if (menuOpen) return
                    sendRelativeCursor(current, dx, dy, 1f)
                }

                override fun resetGamepad() {
                    val current = serviceRef ?: return
                    sendInput("resetGamepad") { current.resetGamepad() }
                }
            })
            val textInputSink = object : GameTextInputSink {
                override fun sendKey(key: Int) {
                    val current = serviceRef ?: return
                    sendInput("textKey") {
                        current.sendKey(key, 0, KeyMapping.GLFW_PRESS, 0)
                        current.sendKey(key, 0, KeyMapping.GLFW_RELEASE, 0)
                    }
                }

                override fun sendChar(ch: Char) {
                    val current = serviceRef ?: return
                    sendInput("textChar") { current.sendChar(ch) }
                }
            }
            val controllerSink = object : VirtualControllerSink {
                override fun sendKey(key: Int, action: Int) {
                    val current = serviceRef ?: return
                    sendInput("controllerKey") { current.sendKey(key, 0, action, 0) }
                }

                override fun sendMouseButton(button: Int, action: Int) {
                    val current = serviceRef ?: return
                    sendInput("controllerMouse") { current.sendMouseButton(button, action, 0) }
                }

                override fun sendCursorPosAbsolute(x: Float, y: Float) {
                    val current = serviceRef ?: return
                    sendAbsoluteCursorFromWindow(current, x, y)
                }

                override fun sendCursorPosRelative(dx: Float, dy: Float) {
                    val current = serviceRef ?: return
                    sendRelativeCursor(current, dx, dy, settingsRef?.touchLookSensitivity ?: 1f)
                }

                override fun sendScroll(dy: Double) {
                    val current = serviceRef ?: return
                    sendInput("controllerScroll") { current.sendScroll(0.0, dy) }
                }

                override fun toggleKeyboard() {
                    overlayHost?.toggleKeyboard()
                }

                override fun isGrabbing(): Boolean = grabbing
            }
            val host = GameOverlayHost(
                activity,
                container,
                textInputSink,
                controllerSink,
                onReleaseGameInput = { releaseGameInput() },
                onMenuVisibilityChanged = { open ->
                    menuOpen = open
                    if (open) {
                        gamepadInput?.reset()
                    }
                    updateGyro()
                    updatePointerCursor()
                },
                onReturnToLauncher = { suspendToLauncher() },
                onStopGame = { GameServiceClient.stopActiveGames() },
                onQuickInput = { text -> sendQuickInput(service, text) },
            )
            previousSoftInputMode = activity.window.attributes.softInputMode
            activity.window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_NOTHING)
            settingsRef = settings
            gyroInput = gyro
            gamepadInput = gamepad
            val listener: (String) -> Unit = { key ->
                if (key == OverlaySettings.KEY_GAMEPAD_ENABLED && !settings.gamepadEnabled) {
                    gamepad.reset()
                }
                updateGyro()
            }
            settingsListener = listener
            settings.addListener(listener)

            val previous = mutableListOf<Pair<View, Int>>()
            for (index in 0 until parent.childCount) {
                val child = parent.getChildAt(index)
                if (child !== container) {
                    previous.add(child to child.visibility)
                }
            }
            surfaceActive = true
            parent.addView(
                container,
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            )
            for ((child, visibility) in previous) {
                if (visibility != View.GONE) {
                    child.visibility = View.INVISIBLE
                }
            }

            root = container
            surfaceView = gameSurface
            overlayHost = host
            serviceRef = service
            hiddenChildren = previous
            windowWidth = 0
            windowHeight = 0
            inputErrorLogged = false
            grabbing = false
            menuOpen = false
            suspended = false
            hasCursor = false
            hasExternalMouse = false
            activeTouchPointerId = -1
            activeMouseButton = -1
            touchMousePressed = false
            pressedKeyboardKeys.clear()
            Log.i(TAG, "覆盖层已添加")
        }
    }

    private fun suspendToLauncher() {
        main.post {
            val container = root ?: return@post
            val parent = container.parent as? ViewGroup ?: return@post
            overlayHost?.closeMenu()
            releaseGameInput()
            suspended = true
            overlayHost?.setSuspended(true)
            for ((child, visibility) in hiddenChildren) {
                child.visibility = visibility
                parent.bringChildToFront(child)
            }
            showResumeButton(parent)
            updateGyro()
            updatePointerCursor()
            Log.i(TAG, "已返回启动器，保留游戏进程")
        }
    }

    private fun resumeFromLauncher() {
        main.post {
            val container = root ?: return@post
            val parent = container.parent as? ViewGroup ?: return@post
            resumeButton?.let { parent.removeView(it) }
            resumeButton = null
            suspended = false
            for ((child, visibility) in hiddenChildren) {
                if (visibility != View.GONE) {
                    child.visibility = View.INVISIBLE
                }
            }
            parent.bringChildToFront(container)
            overlayHost?.setSuspended(false)
            updateGyro()
            updatePointerCursor()
            Log.i(TAG, "已从启动器返回游戏")
        }
    }

    private fun showResumeButton(parent: ViewGroup) {
        resumeButton?.let { parent.removeView(it) }
        val context = parent.context
        val density = context.resources.displayMetrics.density
        val button = TextView(context).apply {
            text = context.getString(R.string.overlay_action_resume_game)
            textSize = 14f
            gravity = Gravity.CENTER
            setTextColor(OverlayTheme.palette.primaryForeground)
            background = OverlayComponents.roundedBackground(OverlayTheme.palette.primary, 999f)
            val px = (16f * density).toInt()
            val py = (10f * density).toInt()
            setPadding(px, py, px, py)
            elevation = 8f * density
            isClickable = true
            setOnClickListener { resumeFromLauncher() }
        }
        val margin = (24f * density).toInt()
        val params = FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
        ).apply {
            gravity = Gravity.BOTTOM or Gravity.END
            setMargins(margin, margin, margin, margin)
        }
        parent.addView(button, params)
        resumeButton = button
    }

    fun hide() {
        main.post {
            val container = root ?: return@post
            val parent = container.parent as? ViewGroup
            resumeButton?.let { parent?.removeView(it) }
            resumeButton = null
            serviceRef = null
            gyroInput?.setActive(false)
            gyroInput = null
            gamepadInput?.reset()
            gamepadInput = null
            settingsRef?.let { settings ->
                settingsListener?.let { settings.removeListener(it) }
            }
            settingsListener = null
            settingsRef = null
            overlayHost?.updatePointerCursor(0f, 0f, false)
            overlayHost?.destroy()
            overlayHost = null
            releaseGameInput()
            surfaceActive = false
            parent?.removeView(container)
            for ((child, visibility) in hiddenChildren) {
                child.visibility = visibility
            }
            hiddenChildren.clear()
            root = null
            surfaceView = null
            serviceRef = null
            windowWidth = 0
            windowHeight = 0
            grabbing = false
            menuOpen = false
            suspended = false
            hasCursor = false
            hasExternalMouse = false
            activeTouchPointerId = -1
            activeMouseButton = -1
            touchMousePressed = false
            pressedKeyboardKeys.clear()
            previousSoftInputMode?.let { mode ->
                activityRef?.get()?.window?.setSoftInputMode(mode)
            }
            previousSoftInputMode = null
            Log.i(TAG, "覆盖层已移除")
        }
    }

    fun onGrabStateChanged(grabbing: Boolean) {
        main.post {
            this.grabbing = grabbing
            if (grabbing && !hasCursor) {
                cursorX = (windowWidth / 2f).coerceAtLeast(0f)
                cursorY = (windowHeight / 2f).coerceAtLeast(0f)
                hasCursor = true
            }
            updateGyro()
            updatePointerCursor()
        }
    }

    fun onActivityResume() {
        main.post {
            activityResumed = true
            updateGyro()
            updatePointerCursor()
        }
    }

    fun onActivityPause() {
        main.post {
            activityResumed = false
            overlayHost?.closeKeyboard()
            gyroInput?.setActive(false)
            gamepadInput?.reset()
            releaseGameInput()
            updatePointerCursor()
        }
    }

    fun dispatchKeyEvent(event: KeyEvent): Boolean {
        if (suspended) return false
        val host = overlayHost
        if (host != null && host.handleKeyEvent(event)) return true
        if (host?.isMenuOpen() == true) return false
        val service = serviceRef ?: return false
        if (root == null) return false
        if (host?.isKeyboardOpen() == true) return false
        if (GamepadInput.isGamepadSource(event.source)) {
            return gamepadInput?.handleKeyEvent(event) ?: false
        }
        val key = KeyMapping.glfwKey(event.keyCode) ?: return false
        val action = KeyMapping.glfwAction(event) ?: return false
        val mods = KeyMapping.glfwMods(event)
        sendInput("sendKey") { service.sendKey(key, 0, action, mods) }
        if (action == KeyMapping.GLFW_RELEASE) {
            pressedKeyboardKeys.remove(key)
        } else {
            pressedKeyboardKeys.add(key)
            val ch = KeyMapping.glfwChar(event)
            if (ch != null) {
                sendInput("sendChar") { service.sendChar(ch) }
            }
        }
        return true
    }

    fun dispatchGenericMotionEvent(event: MotionEvent): Boolean {
        if (suspended) return false
        if (overlayHost?.isMenuOpen() == true) return true
        val service = serviceRef ?: return false
        if (root == null) return false
        if (GamepadInput.isJoystickSource(event.source)) {
            return gamepadInput?.handleMotionEvent(event) ?: false
        }
        if ((event.source and InputDevice.SOURCE_MOUSE) == InputDevice.SOURCE_MOUSE) {
            return handleMouseGenericMotion(service, event)
        }
        return false
    }

    private fun handleMouseGenericMotion(service: IGameService, event: MotionEvent): Boolean {
        if (settingsRef?.physicalMouseControl != true) return true
        when (event.actionMasked) {
            MotionEvent.ACTION_HOVER_ENTER -> {
                hasExternalMouse = false
                return true
            }
            MotionEvent.ACTION_HOVER_EXIT -> {
                hasExternalMouse = false
                return true
            }
            MotionEvent.ACTION_HOVER_MOVE -> {
                val x = event.x
                val y = event.y
                if (hasExternalMouse) {
                    val dx = x - lastExternalMouseX
                    val dy = y - lastExternalMouseY
                    if (grabbing) {
                        val sensitivity = settingsRef?.externalMouseSensitivity ?: 1f
                        sendRelativeCursor(service, dx, dy, sensitivity)
                    } else {
                        sendVisibleExternalCursor(service, x, y)
                    }
                } else if (!grabbing) {
                    sendVisibleExternalCursor(service, x, y)
                }
                lastExternalMouseX = x
                lastExternalMouseY = y
                hasExternalMouse = true
                return true
            }
            MotionEvent.ACTION_SCROLL -> {
                val hscroll = event.getAxisValue(MotionEvent.AXIS_HSCROLL)
                val vscroll = event.getAxisValue(MotionEvent.AXIS_VSCROLL)
                if (hscroll != 0f || vscroll != 0f) {
                    sendInput("sendScroll") {
                        service.sendScroll(hscroll.toDouble(), -vscroll.toDouble())
                    }
                }
                return true
            }
            else -> return true
        }
    }

    private fun sendVisibleExternalCursor(service: IGameService, x: Float, y: Float) {
        val view = root ?: return
        val viewWidth = view.width.coerceAtLeast(1).toFloat()
        val viewHeight = view.height.coerceAtLeast(1).toFloat()
        val sensitivity = settingsRef?.externalMouseVisibleSensitivity ?: 1f
        val mappedX = (((x - viewWidth / 2f) * sensitivity) + viewWidth / 2f).coerceIn(0f, viewWidth)
        val mappedY = (((y - viewHeight / 2f) * sensitivity) + viewHeight / 2f).coerceIn(0f, viewHeight)
        sendAbsoluteCursorFromWindow(service, mappedX, mappedY)
    }

    private fun handleTouch(service: IGameService, touched: View, event: MotionEvent): Boolean {
        if (suspended) return false
        if (overlayHost?.isKeyboardOpen() == true) return true
        if (event.isFromSource(InputDevice.SOURCE_MOUSE) ||
            event.getToolType(0) == MotionEvent.TOOL_TYPE_MOUSE
        ) {
            if (settingsRef?.physicalMouseControl != true) return true
            return handleMouseTouch(service, touched, event)
        }
        val settings = settingsRef
        if (settings?.gestureEnabled == false) return true
        if (settings?.disableLeftHalfTouch == true && touched.width > 0 && event.x < touched.width / 2f) return true
        val buildMode = settings?.gestureMode == TouchGestureMode.BUILD
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                activeTouchPointerId = event.getPointerId(0)
                touchDownX = event.x
                touchDownY = event.y
                touchLastX = event.x
                touchLastY = event.y
                touchDownTime = SystemClock.uptimeMillis()
                touchMoved = false
                touchMousePressed = false
                if (!grabbing) {
                    sendAbsoluteCursor(service, touched, event.x, event.y)
                    if (settings?.mouseControlMode == MouseControlMode.DRAG) {
                        sendInput("sendMouseButton") {
                            service.sendMouseButton(0, KeyMapping.GLFW_PRESS, 0)
                        }
                        touchMousePressed = true
                    }
                } else if (buildMode) {
                    sendAbsoluteCursor(service, touched, event.x, event.y)
                }
            }
            MotionEvent.ACTION_MOVE -> {
                val index = event.findPointerIndex(activeTouchPointerId)
                if (index < 0) return true
                val x = event.getX(index)
                val y = event.getY(index)
                if (hypot((x - touchDownX).toDouble(), (y - touchDownY).toDouble()) > touchSlop(touched)) {
                    touchMoved = true
                }
                if (grabbing && !buildMode) {
                    val sensitivity = settingsRef?.touchLookSensitivity ?: 1f
                    sendRelativeCursor(service, x - touchLastX, y - touchLastY, sensitivity)
                } else {
                    sendAbsoluteCursor(service, touched, x, y)
                }
                touchLastX = x
                touchLastY = y
            }
            MotionEvent.ACTION_UP -> {
                val index = event.findPointerIndex(activeTouchPointerId)
                val x = if (index >= 0) event.getX(index) else event.x
                val y = if (index >= 0) event.getY(index) else event.y
                if (grabbing) {
                    val quickTap = !touchMoved && SystemClock.uptimeMillis() - touchDownTime < 300L
                    if (quickTap) {
                        sendInput("sendMouseButton") {
                            service.sendMouseButton(0, KeyMapping.GLFW_PRESS, 0)
                        }
                        sendInput("sendMouseButton") {
                            service.sendMouseButton(0, KeyMapping.GLFW_RELEASE, 0)
                        }
                    }
                } else {
                    sendAbsoluteCursor(service, touched, x, y)
                    if (touchMousePressed) {
                        sendInput("sendMouseButton") {
                            service.sendMouseButton(0, KeyMapping.GLFW_RELEASE, 0)
                        }
                        touchMousePressed = false
                    } else if (!touchMoved && SystemClock.uptimeMillis() - touchDownTime < 300L) {
                        sendInput("sendMouseButton") {
                            service.sendMouseButton(0, KeyMapping.GLFW_PRESS, 0)
                        }
                        sendInput("sendMouseButton") {
                            service.sendMouseButton(0, KeyMapping.GLFW_RELEASE, 0)
                        }
                    }
                }
                activeTouchPointerId = -1
            }
            MotionEvent.ACTION_CANCEL -> {
                if (touchMousePressed) {
                    sendInput("sendMouseButton") {
                        service.sendMouseButton(0, KeyMapping.GLFW_RELEASE, 0)
                    }
                    touchMousePressed = false
                }
                activeTouchPointerId = -1
                if (activeMouseButton >= 0) {
                    val button = activeMouseButton
                    activeMouseButton = -1
                    sendInput("sendMouseButton") {
                        service.sendMouseButton(button, KeyMapping.GLFW_RELEASE, 0)
                    }
                }
            }
        }
        return true
    }

    private fun handleMouseTouch(service: IGameService, touched: View, event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                activeMouseButton = mouseButton(event)
                if (!grabbing) {
                    sendAbsoluteCursor(service, touched, event.x, event.y)
                }
                sendInput("sendMouseButton") {
                    service.sendMouseButton(activeMouseButton, KeyMapping.GLFW_PRESS, 0)
                }
            }
            MotionEvent.ACTION_MOVE -> {
                if (!grabbing) {
                    sendAbsoluteCursor(service, touched, event.x, event.y)
                }
            }
            MotionEvent.ACTION_UP -> {
                if (!grabbing) {
                    sendAbsoluteCursor(service, touched, event.x, event.y)
                }
                val button = if (activeMouseButton >= 0) activeMouseButton else mouseButton(event)
                activeMouseButton = -1
                sendInput("sendMouseButton") {
                    service.sendMouseButton(button, KeyMapping.GLFW_RELEASE, 0)
                }
            }
            MotionEvent.ACTION_CANCEL -> {
                if (activeMouseButton >= 0) {
                    val button = activeMouseButton
                    activeMouseButton = -1
                    sendInput("sendMouseButton") {
                        service.sendMouseButton(button, KeyMapping.GLFW_RELEASE, 0)
                    }
                }
            }
        }
        return true
    }

    private fun mouseButton(event: MotionEvent): Int = when (event.actionButton) {
        MotionEvent.BUTTON_PRIMARY -> 0
        MotionEvent.BUTTON_SECONDARY -> 1
        MotionEvent.BUTTON_TERTIARY -> 2
        else -> when {
            event.buttonState and MotionEvent.BUTTON_SECONDARY != 0 -> 1
            event.buttonState and MotionEvent.BUTTON_TERTIARY != 0 -> 2
            else -> 0
        }
    }

    private fun handleGyroRotate(dxRadians: Float, dyRadians: Float) {
        if (suspended || !grabbing || menuOpen) return
        val service = serviceRef ?: return
        val settings = settingsRef
        val sensitivity = settings?.gyroSensitivity ?: 1f
        val scale = GYRO_GAIN * sensitivity
        val dx = if (settings?.gyroInvertX == true) -dxRadians else dxRadians
        val dy = if (settings?.gyroInvertY == true) -dyRadians else dyRadians
        sendRelativeCursor(service, dx * scale, dy * scale, 1f)
    }

    private fun updateGyro() {
        val settings = settingsRef
        val shouldRun = root != null &&
            !suspended &&
            grabbing &&
            !menuOpen &&
            activityResumed &&
            serviceRef != null &&
            settings?.gyroEnabled == true
        gyroInput?.setActive(shouldRun)
    }

    private fun updatePointerCursor() {
        val host = overlayHost ?: return
        val visible = root != null &&
            !suspended &&
            !grabbing &&
            hasCursor &&
            !menuOpen &&
            activityResumed &&
            host.isMenuOpen().not()
        if (visible) {
            host.updatePointerCursor(cursorX, cursorY, true)
        } else {
            host.updatePointerCursor(0f, 0f, false)
        }
    }

    private fun releaseGameInput() {
        val service = serviceRef
        if (service != null) {
            sendInput("releaseGameInput") {
                for (button in 0..2) {
                    service.sendMouseButton(button, KeyMapping.GLFW_RELEASE, 0)
                }
            }
            for (key in pressedKeyboardKeys) {
                sendInput("releaseKey") { service.sendKey(key, 0, KeyMapping.GLFW_RELEASE, 0) }
            }
        }
        pressedKeyboardKeys.clear()
        if (service != null && touchMousePressed) {
            sendInput("releaseMouse") { service.sendMouseButton(0, KeyMapping.GLFW_RELEASE, 0) }
        }
        touchMousePressed = false
        if (service != null && activeMouseButton >= 0) {
            val button = activeMouseButton
            activeMouseButton = -1
            sendInput("releaseMouse") { service.sendMouseButton(button, KeyMapping.GLFW_RELEASE, 0) }
        }
        activeMouseButton = -1
        activeTouchPointerId = -1
        gamepadInput?.reset()
    }

    private fun sendAbsoluteCursor(service: IGameService, touched: View, x: Float, y: Float) {
        val viewWidth = touched.width
        val viewHeight = touched.height
        if (viewWidth <= 0 || viewHeight <= 0) return
        val width = windowWidth.takeIf { it > 0 } ?: viewWidth
        val height = windowHeight.takeIf { it > 0 } ?: viewHeight
        cursorX = x / viewWidth * width
        cursorY = y / viewHeight * height
        hasCursor = true
        updatePointerCursor()
        sendInput("sendCursorPos") { service.sendCursorPos(cursorX, cursorY) }
    }

    private fun sendAbsoluteCursorFromWindow(service: IGameService, x: Float, y: Float) {
        val container = root ?: return
        val viewWidth = container.width
        val viewHeight = container.height
        if (viewWidth <= 0 || viewHeight <= 0) return
        val width = windowWidth.takeIf { it > 0 } ?: viewWidth
        val height = windowHeight.takeIf { it > 0 } ?: viewHeight
        cursorX = x / viewWidth * width
        cursorY = y / viewHeight * height
        hasCursor = true
        updatePointerCursor()
        sendInput("sendCursorPos") { service.sendCursorPos(cursorX, cursorY) }
    }

    private fun sendRelativeCursor(
        service: IGameService,
        dx: Float,
        dy: Float,
        sensitivity: Float,
    ) {
        if (dx == 0f && dy == 0f) return
        if (!hasCursor) {
            cursorX = (windowWidth / 2f).coerceAtLeast(0f)
            cursorY = (windowHeight / 2f).coerceAtLeast(0f)
            hasCursor = true
        }
        cursorX += dx * sensitivity
        cursorY += dy * sensitivity
        updatePointerCursor()
        sendInput("sendCursorPos") { service.sendCursorPos(cursorX, cursorY) }
    }

    private fun touchSlop(view: View): Float =
        android.view.ViewConfiguration.get(view.context).scaledTouchSlop.toFloat() * 2f

    private fun sendQuickInput(service: IGameService, text: String) {
        val clean = text.replace('\n', ' ').replace('\r', ' ')
        sendInput("quickInputOpen") {
            service.sendKey(84, 0, KeyMapping.GLFW_PRESS, 0)
            service.sendKey(84, 0, KeyMapping.GLFW_RELEASE, 0)
        }
        main.postDelayed({
            if (suspended || serviceRef !== service) return@postDelayed
            for (ch in clean) {
                if (Character.isISOControl(ch)) continue
                sendInput("quickInputChar") { service.sendChar(ch) }
            }
            main.postDelayed({
                if (suspended || serviceRef !== service) return@postDelayed
                sendInput("quickInputSend") {
                    service.sendKey(257, 0, KeyMapping.GLFW_PRESS, 0)
                    service.sendKey(257, 0, KeyMapping.GLFW_RELEASE, 0)
                }
            }, 120L)
        }, 120L)
    }

    private fun sendInput(name: String, block: () -> Unit) {
        try {
            block()
        } catch (error: Throwable) {
            if (!inputErrorLogged) {
                inputErrorLogged = true
                Log.e(TAG, "$name 失败（后续输入错误不再重复记录）", error)
            }
        }
    }

    private inline fun call(name: String, block: () -> Unit) {
        try {
            block()
        } catch (error: RemoteException) {
            Log.e(TAG, "$name 失败", error)
            hide()
        } catch (error: Exception) {
            Log.e(TAG, "$name 失败", error)
            hide()
        }
    }

    private const val GYRO_GAIN = 600f
    private const val TAG = "QomicexSurfaceOverlay"
}
