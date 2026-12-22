// Evoker Shell — Tema SDDM (adaptación TUI 100 % opaca de crates/evoker/src/modules/lock.rs)
// Sin blur, sin sombras difusas, r = 0, bordes de 1 px y sincronización con palette.json vía theme.conf.user.

import QtQuick 2.15

Item {
    id: root
    width: 1366
    height: 768

    // Inyección compatible con SDDM nativo (propiedades de contexto globales) y entorno de pruebas/preview.
    property var sddmApi: typeof sddm !== "undefined" ? sddm : null
    property var usersApi: typeof userModel !== "undefined" ? userModel : null
    property var sessionsApi: typeof sessionModel !== "undefined" ? sessionModel : null
    property var keyboardApi: typeof keyboard !== "undefined" ? keyboard : null
    property var configApi: typeof config !== "undefined" ? config : null
    property bool isPrimary: typeof primaryScreen !== "undefined" ? Boolean(primaryScreen) : true

    // Constantes fieles a crates/evoker/src/modules/lock.rs
    readonly property int cardWidth: 420
    readonly property int cardHeaderH: 30
    readonly property int selectorH: 26
    readonly property int inputH: 36
    readonly property int statusH: 24
    readonly property int footerH: 22
    readonly property int cardPad: 14
    readonly property int cardGap: 10
    readonly property int maxVisibleMaskChars: 32
    readonly property int faillockThreshold: 3
    readonly property int faillockBaseSecs: 15
    readonly property int faillockMaxSecs: 300

    function cfgString(key, fallback) {
        if (!configApi) {
            return fallback
        }
        var raw = configApi[key]
        if (raw === undefined || raw === null) {
            return fallback
        }
        var text = String(raw).trim()
        return text.length > 0 ? text : fallback
    }

    function cfgColor(key, fallback) {
        var val = cfgString(key, fallback)
        return /^#[0-9A-Fa-f]{6}$/.test(val) ? val : fallback
    }

    function cfgInt(key, fallback, minVal, maxVal) {
        var parsed = parseInt(cfgString(key, String(fallback)), 10)
        if (isNaN(parsed)) {
            return fallback
        }
        return Math.max(minVal, Math.min(maxVal, parsed))
    }

    function hexIsLight(hex) {
        var clean = hex.replace("#", "")
        if (clean.length !== 6) {
            return false
        }
        var r = parseInt(clean.slice(0, 2), 16) / 255.0
        var g = parseInt(clean.slice(2, 4), 16) / 255.0
        var b = parseInt(clean.slice(4, 6), 16) / 255.0
        var lum = 0.2126 * r + 0.7152 * g + 0.0722 * b
        return lum > 0.5
    }

    // Tokens de paleta WCAG AA (sincronizados desde Evoker via theme.conf.user)
    readonly property color colBg: cfgColor("bg", "#11161D")
    readonly property color colSurface: cfgColor("surface", "#171F29")
    readonly property color colChipBg: cfgColor("chip_bg", "#0A0E14")
    readonly property color colBorder: cfgColor("border", "#2C3B4B")
    readonly property color colFg: cfgColor("fg", "#E6EDF3")
    readonly property color colMuted: cfgColor("muted", "#7D93A8")
    readonly property color colAccent1: cfgColor("accent1", "#5FC3D9")
    readonly property color colAccent2: cfgColor("accent2", "#5CC9A7")
    readonly property bool isLightPalette: hexIsLight(cfgColor("bg", "#11161D"))
    readonly property color colErrorBorder: cfgColor("error_border", isLightPalette ? "#B42318" : "#E5534B")
    readonly property color colErrorFg: cfgColor("error_fg", isLightPalette ? "#912018" : "#F28B94")

    readonly property string fontFamily: cfgString("font_family", "JetBrains Mono")
    readonly property int baseFontSize: cfgInt("font_size", 11, 9, 18)
    readonly property string preferredSession: cfgString("preferred_session", "niri").toLowerCase()

    // Estado interno de autenticación (los 6 estados de Evoker v3 + confirmación inline de energía)
    property int currentUserIndex: 0
    property int currentSessionIndex: 0
    property string manualUser: ""
    property bool authenticating: false
    property int failedAttempts: 0
    property string errorMessage: ""
    property int lockoutRemainingSecs: 0
    property bool capsLockFallback: false
    property string pendingPowerAction: "" // "" | "suspend" | "reboot" | "poweroff"

    readonly property bool capsLockActive: (keyboardApi && keyboardApi.capsLock !== undefined)
        ? Boolean(keyboardApi.capsLock)
        : capsLockFallback

    // Estado visual equivalente a LockVisualState en lock.rs
    readonly property string visualState: {
        if (authenticating) {
            return "Authenticating"
        }
        if (lockoutRemainingSecs > 0) {
            return "Faillock"
        }
        if (errorMessage.length > 0) {
            return "Incorrect"
        }
        if (capsLockActive) {
            return "CapsLock"
        }
        if (passwordInput.text.length > 0) {
            return "Typing"
        }
        return "Idle"
    }

    readonly property string badgeLabel: {
        switch (visualState) {
        case "Typing": return "ESCRIBIENDO"
        case "CapsLock": return "BLOQ MAYÚS"
        case "Authenticating": return "AUTENTICANDO"
        case "Incorrect": return "INCORRECTA"
        case "Faillock": return "ESPERA"
        default: return "REPOSO"
        }
    }

    readonly property color cardBorderColor: {
        switch (visualState) {
        case "Incorrect":
        case "Faillock":
            return colErrorBorder
        case "Typing":
        case "Authenticating":
            return colAccent1
        case "CapsLock":
            return colAccent2
        default:
            return colBorder
        }
    }

    readonly property color badgeColor: {
        switch (visualState) {
        case "Incorrect":
        case "Faillock":
            return colErrorFg
        case "Typing":
        case "Authenticating":
            return colAccent1
        case "CapsLock":
            return colAccent2
        default:
            return colMuted
        }
    }

    readonly property string hostDisplay: (sddmApi && sddmApi.hostName) ? String(sddmApi.hostName) : "localhost"

    readonly property string activeUsername: {
        if (userEntries.count > 0 && currentUserIndex >= 0 && currentUserIndex < userEntries.count) {
            var item = userEntries.itemAt(currentUserIndex)
            if (item && item.userName.length > 0) {
                return item.userName
            }
        }
        if (usersApi && usersApi.lastUser && String(usersApi.lastUser).length > 0) {
            return String(usersApi.lastUser)
        }
        return manualUser.length > 0 ? manualUser : "usuario"
    }

    readonly property string activeSessionName: {
        if (sessionEntries.count > 0 && currentSessionIndex >= 0 && currentSessionIndex < sessionEntries.count) {
            var item = sessionEntries.itemAt(currentSessionIndex)
            if (item && item.sessionName.length > 0) {
                return item.sessionName
            }
        }
        return "niri"
    }

    readonly property string identityLine: activeUsername + "@" + hostDisplay + " · " + activeSessionName + " · sddm"

    readonly property bool canSuspend: Boolean(sddmApi && sddmApi.canSuspend)
    readonly property bool canReboot: Boolean(sddmApi && sddmApi.canReboot)
    readonly property bool canPowerOff: Boolean(sddmApi && sddmApi.canPowerOff)
    readonly property bool hasPowerActions: canSuspend || canReboot || canPowerOff

    // Reloj y fecha determinista en español (idéntica a format_lock_date en lock.rs)
    property string clockTimeText: ""
    property string clockDateText: ""

    function pad2(n) {
        return n < 10 ? ("0" + n) : String(n)
    }

    function refreshClock() {
        var now = new Date()
        var days = ["DOMINGO", "LUNES", "MARTES", "MIÉRCOLES", "JUEVES", "VIERNES", "SÁBADO"]
        var months = ["ENE", "FEB", "MAR", "ABR", "MAY", "JUN", "JUL", "AGO", "SEP", "OCT", "NOV", "DIC"]
        clockTimeText = pad2(now.getHours()) + ":" + pad2(now.getMinutes())
        clockDateText = days[now.getDay()] + " · " + pad2(now.getDate()) + " " + months[now.getMonth()] + " " + now.getFullYear()
    }

    function computeFaillockSecs(attempts) {
        var extra = Math.min(6, Math.max(0, attempts - faillockThreshold))
        return Math.min(faillockMaxSecs, faillockBaseSecs * Math.pow(2, extra))
    }

    function resolveInitialIndices() {
        if (userEntries.count > 0) {
            var uIdx = (usersApi && usersApi.lastIndex !== undefined) ? Number(usersApi.lastIndex) : 0
            if (isNaN(uIdx) || uIdx < 0 || uIdx >= userEntries.count) {
                uIdx = 0
            }
            currentUserIndex = uIdx
        }

        if (sessionEntries.count > 0) {
            var sIdx = (sessionsApi && sessionsApi.lastIndex !== undefined) ? Number(sessionsApi.lastIndex) : -1
            if (isNaN(sIdx) || sIdx < 0 || sIdx >= sessionEntries.count) {
                sIdx = 0
                for (var i = 0; i < sessionEntries.count; i++) {
                    var sItem = sessionEntries.itemAt(i)
                    if (sItem) {
                        var hay = (sItem.sessionName + " " + sItem.sessionFile).toLowerCase()
                        if (hay.indexOf(preferredSession) !== -1) {
                            sIdx = i
                            break
                        }
                    }
                }
            }
            currentSessionIndex = sIdx
        }
    }

    function cycleUser(step) {
        if (authenticating || userEntries.count <= 1) {
            return
        }
        currentUserIndex = (currentUserIndex + step + userEntries.count) % userEntries.count
        errorMessage = ""
        focusPassword()
    }

    function cycleSession(step) {
        if (authenticating || sessionEntries.count <= 1) {
            return
        }
        currentSessionIndex = (currentSessionIndex + step + sessionEntries.count) % sessionEntries.count
        focusPassword()
    }

    function clearPassword() {
        if (authenticating) {
            return
        }
        passwordInput.text = ""
        errorMessage = ""
    }

    function submitLogin() {
        if (!isPrimary || authenticating || lockoutRemainingSecs > 0) {
            return
        }
        if (pendingPowerAction.length > 0) {
            confirmPendingPowerAction()
            return
        }
        if (passwordInput.text.length === 0) {
            return
        }
        authenticating = true
        errorMessage = ""
        if (sddmApi && typeof sddmApi.login === "function") {
            sddmApi.login(activeUsername, passwordInput.text, currentSessionIndex)
        }
    }

    function requestPowerAction(action) {
        if (authenticating) {
            return
        }
        if (action === "suspend" && !canSuspend) return
        if (action === "reboot" && !canReboot) return
        if (action === "poweroff" && !canPowerOff) return
        pendingPowerAction = (pendingPowerAction === action) ? "" : action
    }

    function confirmPendingPowerAction() {
        var action = pendingPowerAction
        pendingPowerAction = ""
        if (!sddmApi) {
            return
        }
        if (action === "suspend" && canSuspend && typeof sddmApi.suspend === "function") {
            sddmApi.suspend()
        } else if (action === "reboot" && canReboot && typeof sddmApi.reboot === "function") {
            sddmApi.reboot()
        } else if (action === "poweroff" && canPowerOff && typeof sddmApi.powerOff === "function") {
            sddmApi.powerOff()
        }
    }

    function focusPassword() {
        if (isPrimary) {
            passwordInput.forceActiveFocus()
        }
    }

    function handleLoginFailed() {
        authenticating = false
        passwordInput.text = ""
        failedAttempts += 1
        if (failedAttempts >= faillockThreshold) {
            lockoutRemainingSecs = computeFaillockSecs(failedAttempts)
            errorMessage = ""
            lockoutTimer.restart()
        } else {
            errorMessage = "CONTRASEÑA INCORRECTA"
        }
        focusPassword()
    }

    function handleLoginSucceeded() {
        authenticating = false
        failedAttempts = 0
        lockoutRemainingSecs = 0
        errorMessage = ""
        passwordInput.text = ""
    }

    Component.onCompleted: {
        refreshClock()
        resolveInitialIndices()
        focusPassword()
    }

    // Lectores seguros para QAbstractListModel (compatibles con Qt5/Qt6 SDDM y ListModel en tests)
    Item {
        visible: false
        Repeater {
            id: userEntries
            model: root.usersApi
            delegate: Item {
                property string userName: (typeof model.name !== "undefined" && model.name !== null)
                    ? String(model.name) : ""
                property string realName: (typeof model.realName !== "undefined" && model.realName !== null)
                    ? String(model.realName) : ""
            }
            onCountChanged: root.resolveInitialIndices()
        }
        Repeater {
            id: sessionEntries
            model: root.sessionsApi
            delegate: Item {
                property string sessionName: (typeof model.name !== "undefined" && model.name !== null)
                    ? String(model.name) : ""
                property string sessionFile: (typeof model.file !== "undefined" && model.file !== null)
                    ? String(model.file) : ""
            }
            onCountChanged: root.resolveInitialIndices()
        }
    }

    Connections {
        target: root.sddmApi
        ignoreUnknownSignals: true
        function onLoginFailed() {
            root.handleLoginFailed()
        }
        function onLoginSucceeded() {
            root.handleLoginSucceeded()
        }
        function onInformationMessage(message) {
            if (message && String(message).trim().length > 0) {
                root.errorMessage = String(message).trim().toUpperCase()
            }
        }
    }

    // Reloj sin desperdicio de CPU (1 tick cada 15 s para alinear minutos limpiamente)
    Timer {
        interval: 15000
        running: true
        repeat: true
        onTriggered: root.refreshClock()
    }

    // Cuenta regresiva local de faillock (solo activo mientras lockoutRemainingSecs > 0)
    Timer {
        id: lockoutTimer
        interval: 1000
        running: root.lockoutRemainingSecs > 0
        repeat: true
        onTriggered: {
            if (root.lockoutRemainingSecs > 0) {
                root.lockoutRemainingSecs -= 1
            }
            if (root.lockoutRemainingSecs <= 0) {
                stop()
                root.focusPassword()
            }
        }
    }

    // Fondo 100 % opaco + marco exterior nítido de 1 px (sin blur, sin alfa, r = 0)
    Rectangle {
        id: backgroundFrame
        anchors.fill: parent
        color: root.colBg
        border.width: 1
        border.color: root.colBorder
        radius: 0

        MouseArea {
            anchors.fill: parent
            onClicked: root.focusPassword()
        }
    }

    // Bloque central idéntico al layout vertical de lock.rs
    Column {
        id: centerBlock
        anchors.centerIn: parent
        spacing: 0
        width: Math.min(root.cardWidth, root.width - 16)

        // Reloj grande centrado (56 px)
        Item {
            width: parent.width
            height: 76
            Text {
                id: clockLabel
                anchors.centerIn: parent
                text: root.clockTimeText
                color: root.colFg
                font.family: root.fontFamily
                font.pixelSize: 56
                font.weight: Font.Normal
                renderType: Text.NativeRendering
            }
        }

        Item { width: 1; height: 8 }

        // Fecha local en español (14 px)
        Item {
            width: parent.width
            height: 24
            Text {
                id: dateLabel
                anchors.centerIn: parent
                text: root.clockDateText
                color: root.colMuted
                font.family: root.fontFamily
                font.pixelSize: 14
                renderType: Text.NativeRendering
            }
        }

        Item { width: 1; height: root.isPrimary ? 8 : 24 }

        // Monitores secundarios: vista limpia sin duplicar el campo de contraseña
        Item {
            visible: !root.isPrimary
            width: parent.width
            height: 22
            Text {
                id: secondaryBanner
                anchors.centerIn: parent
                text: "[ EVOKER · SDDM ]"
                color: root.colMuted
                font.family: root.fontFamily
                font.pixelSize: root.baseFontSize + 1
                renderType: Text.NativeRendering
            }
        }

        // Línea de identidad (monitor primario)
        Item {
            visible: root.isPrimary
            width: parent.width
            height: 22
            Text {
                id: identityLabel
                anchors.centerIn: parent
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                elide: Text.ElideMiddle
                text: root.identityLine
                color: root.colMuted
                font.family: root.fontFamily
                font.pixelSize: root.baseFontSize + 1
                renderType: Text.NativeRendering
            }
        }

        Item {
            visible: root.isPrimary
            width: 1
            height: 24
        }

        // Tarjeta centrada `[ EVOKER LOGIN ]` (fiel a `[ SESSION LOCK ]` en lock.rs)
        Rectangle {
            id: loginCard
            visible: root.isPrimary
            width: parent.width
            height: cardContentCol.implicitHeight + 2
            color: root.colSurface
            border.width: 1
            border.color: root.cardBorderColor
            radius: 0

            Column {
                id: cardContentCol
                x: 1
                y: 1
                width: parent.width - 2
                spacing: 0

                // Header de tarjeta (30 px, chip_bg)
                Rectangle {
                    id: cardHeader
                    width: parent.width
                    height: root.cardHeaderH
                    color: root.colChipBg
                    radius: 0

                    Text {
                        anchors.left: parent.left
                        anchors.leftMargin: root.cardPad
                        anchors.verticalCenter: parent.verticalCenter
                        text: "[ EVOKER LOGIN ]"
                        color: root.colFg
                        font.family: root.fontFamily
                        font.pixelSize: root.baseFontSize + 1
                        renderType: Text.NativeRendering
                    }

                    Text {
                        id: stateBadge
                        anchors.right: parent.right
                        anchors.rightMargin: root.cardPad
                        anchors.verticalCenter: parent.verticalCenter
                        text: root.badgeLabel
                        color: root.badgeColor
                        font.family: root.fontFamily
                        font.pixelSize: root.baseFontSize + 1
                        renderType: Text.NativeRendering
                    }
                }

                // Divisor horizontal 1 px
                Rectangle {
                    width: parent.width
                    height: 1
                    color: root.cardBorderColor
                }

                // Cuerpo interior con padding 14 px
                Item {
                    width: parent.width
                    height: innerBodyCol.implicitHeight + (root.cardPad * 2)

                    Column {
                        id: innerBodyCol
                        x: root.cardPad
                        y: root.cardPad
                        width: parent.width - (root.cardPad * 2)
                        spacing: root.cardGap

                        // Fila compacta de selectores SDDM: [ USR ] y [ SES ]
                        Row {
                            width: parent.width
                            spacing: 8

                            Rectangle {
                                id: userChip
                                width: Math.floor((parent.width - 8) / 2)
                                height: root.selectorH
                                color: root.colChipBg
                                border.width: 1
                                border.color: userChipMouse.containsMouse ? root.colAccent1 : root.colBorder
                                radius: 0

                                Text {
                                    anchors.fill: parent
                                    anchors.leftMargin: 8
                                    anchors.rightMargin: 8
                                    verticalAlignment: Text.AlignVCenter
                                    elide: Text.ElideRight
                                    text: "USR: " + root.activeUsername
                                    color: root.colFg
                                    font.family: root.fontFamily
                                    font.pixelSize: root.baseFontSize
                                    renderType: Text.NativeRendering
                                }

                                MouseArea {
                                    id: userChipMouse
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    cursorShape: userEntries.count > 1 ? Qt.PointingHandCursor : Qt.ArrowCursor
                                    onClicked: root.cycleUser(1)
                                }
                            }

                            Rectangle {
                                id: sessionChip
                                width: parent.width - userChip.width - 8
                                height: root.selectorH
                                color: root.colChipBg
                                border.width: 1
                                border.color: sessionChipMouse.containsMouse ? root.colAccent1 : root.colBorder
                                radius: 0

                                Text {
                                    anchors.fill: parent
                                    anchors.leftMargin: 8
                                    anchors.rightMargin: 8
                                    verticalAlignment: Text.AlignVCenter
                                    elide: Text.ElideRight
                                    text: "SES: " + root.activeSessionName
                                    color: root.colAccent1
                                    font.family: root.fontFamily
                                    font.pixelSize: root.baseFontSize
                                    renderType: Text.NativeRendering
                                }

                                MouseArea {
                                    id: sessionChipMouse
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    cursorShape: sessionEntries.count > 1 ? Qt.PointingHandCursor : Qt.ArrowCursor
                                    onClicked: root.cycleSession(1)
                                }
                            }
                        }

                        // Campo de contraseña TUI (36 px, asteriscos + cursor bloque sólido accent1)
                        Rectangle {
                            id: passwordBox
                            width: parent.width
                            height: root.inputH
                            color: root.colBg
                            border.width: 1
                            border.color: root.cardBorderColor
                            radius: 0
                            clip: true

                            // TextInput oculto que captura entrada de teclado y atajos de forma nativa
                            TextInput {
                                id: passwordInput
                                anchors.fill: parent
                                opacity: 0
                                echoMode: TextInput.Password
                                maximumLength: 512
                                enabled: root.isPrimary && !root.authenticating && root.lockoutRemainingSecs <= 0
                                focus: root.isPrimary

                                onTextChanged: {
                                    if (text.length > 0 && root.errorMessage.length > 0) {
                                        root.errorMessage = ""
                                    }
                                    if (text.length > 0 && root.pendingPowerAction.length > 0) {
                                        root.pendingPowerAction = ""
                                    }
                                }

                                Keys.onPressed: function(event) {
                                    if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                                        root.submitLogin()
                                        event.accepted = true
                                    } else if (event.key === Qt.Key_Escape) {
                                        if (root.pendingPowerAction.length > 0) {
                                            root.pendingPowerAction = ""
                                        } else {
                                            root.clearPassword()
                                        }
                                        event.accepted = true
                                    } else if ((event.modifiers & Qt.ControlModifier) && event.key === Qt.Key_U) {
                                        root.clearPassword()
                                        event.accepted = true
                                    } else if (event.key === Qt.Key_F2 || ((event.modifiers & Qt.AltModifier) && event.key === Qt.Key_U)) {
                                        root.cycleUser(1)
                                        event.accepted = true
                                    } else if (event.key === Qt.Key_F3 || ((event.modifiers & Qt.AltModifier) && event.key === Qt.Key_S)) {
                                        root.cycleSession(1)
                                        event.accepted = true
                                    } else if (event.key === Qt.Key_F5) {
                                        root.requestPowerAction("suspend")
                                        event.accepted = true
                                    } else if (event.key === Qt.Key_F6) {
                                        root.requestPowerAction("reboot")
                                        event.accepted = true
                                    } else if (event.key === Qt.Key_F7) {
                                        root.requestPowerAction("poweroff")
                                        event.accepted = true
                                    } else if (event.key === Qt.Key_CapsLock) {
                                        root.capsLockFallback = !root.capsLockFallback
                                    }
                                }
                            }

                            MouseArea {
                                anchors.fill: parent
                                onClicked: root.focusPassword()
                            }

                            // Render TUI exacto dentro de la caja de contraseña
                            Item {
                                anchors.fill: parent
                                anchors.leftMargin: 10
                                anchors.rightMargin: 10

                                // Texto en estados especiales o placeholder
                                Text {
                                    id: inputDisplayText
                                    anchors.left: parent.left
                                    anchors.verticalCenter: parent.verticalCenter
                                    visible: root.visualState === "Authenticating"
                                        || root.visualState === "Faillock"
                                        || ((root.visualState === "Idle" || root.visualState === "Incorrect") && passwordInput.text.length === 0)
                                    text: {
                                        if (root.visualState === "Authenticating") {
                                            return "VERIFICANDO PAM..."
                                        }
                                        if (root.visualState === "Faillock") {
                                            return "ESPERA " + root.lockoutRemainingSecs + "s (" + root.failedAttempts + " FALLOS)"
                                        }
                                        if (root.visualState === "Incorrect") {
                                            return "REINTENTAR CONTRASEÑA"
                                        }
                                        return "INTRODUCE CONTRASEÑA"
                                    }
                                    color: {
                                        if (root.visualState === "Authenticating") return root.colAccent1
                                        if (root.visualState === "Faillock") return root.colErrorFg
                                        return root.colMuted
                                    }
                                    font.family: root.fontFamily
                                    font.pixelSize: root.baseFontSize + 1
                                    renderType: Text.NativeRendering
                                }

                                // Asteriscos enmascarados + bloque cursor sólido accent1 (7x24 px)
                                Row {
                                    anchors.left: parent.left
                                    anchors.verticalCenter: parent.verticalCenter
                                    spacing: 3
                                    visible: !inputDisplayText.visible

                                    Text {
                                        id: maskedText
                                        anchors.verticalCenter: parent.verticalCenter
                                        text: "*".repeat(Math.min(passwordInput.text.length, root.maxVisibleMaskChars))
                                        color: root.colFg
                                        font.family: root.fontFamily
                                        font.pixelSize: root.baseFontSize + 1
                                        renderType: Text.NativeRendering
                                    }

                                    Rectangle {
                                        id: solidCursor
                                        anchors.verticalCenter: parent.verticalCenter
                                        width: 7
                                        height: 22
                                        color: root.colAccent1
                                        radius: 0
                                    }
                                }
                            }
                        }

                        // Línea de estado (24 px)
                        Item {
                            width: parent.width
                            height: root.statusH

                            Text {
                                id: statusLabel
                                anchors.left: parent.left
                                anchors.right: parent.right
                                anchors.verticalCenter: parent.verticalCenter
                                elide: Text.ElideRight
                                text: {
                                    if (root.pendingPowerAction === "suspend") {
                                        return "¿SUSPENDER EQUIPO? [ ENTER SÍ · ESC NO ]"
                                    }
                                    if (root.pendingPowerAction === "reboot") {
                                        return "¿REINICIAR EQUIPO? [ ENTER SÍ · ESC NO ]"
                                    }
                                    if (root.pendingPowerAction === "poweroff") {
                                        return "¿APAGAR EQUIPO? [ ENTER SÍ · ESC NO ]"
                                    }
                                    switch (root.visualState) {
                                    case "Incorrect":
                                        return root.errorMessage.length > 0 ? root.errorMessage : "CONTRASEÑA INCORRECTA"
                                    case "Faillock":
                                        return "BLOQUEO TEMPORAL · ESPERA " + root.lockoutRemainingSecs + "s (" + root.failedAttempts + " FALLOS)"
                                    case "CapsLock":
                                        return "BLOQ MAYÚS ACTIVO"
                                    case "Authenticating":
                                        return "ESPERANDO RESPUESTA PAM..."
                                    case "Typing":
                                        return passwordInput.text.length + " CARACTERES"
                                    default:
                                        return "LISTO PARA INICIAR SESIÓN"
                                    }
                                }
                                color: {
                                    if (root.pendingPowerAction.length > 0) return root.colAccent2
                                    if (root.visualState === "Incorrect" || root.visualState === "Faillock") return root.colErrorFg
                                    if (root.visualState === "CapsLock") return root.colAccent2
                                    return root.colMuted
                                }
                                font.family: root.fontFamily
                                font.pixelSize: root.baseFontSize + 1
                                renderType: Text.NativeRendering
                            }
                        }

                        // Pie de atajos (22 px)
                        Item {
                            width: parent.width
                            height: root.footerH

                            Text {
                                id: footerLabel
                                anchors.left: parent.left
                                anchors.right: parent.right
                                anchors.verticalCenter: parent.verticalCenter
                                elide: Text.ElideRight
                                text: (root.capsLockActive && root.visualState === "Incorrect")
                                    ? "BLOQ MAYÚS ACTIVO · ENTER ENTRAR · CTRL+U LIMPIAR"
                                    : "ENTER ENTRAR · F2 USUARIO · F3 SESIÓN · CTRL+U LIMPIAR"
                                color: root.colMuted
                                font.family: root.fontFamily
                                font.pixelSize: Math.max(9, root.baseFontSize - 1)
                                renderType: Text.NativeRendering
                            }
                        }
                    }
                }
            }
        }

        // Separador hacia la barra compacta de energía SDDM
        Item {
            visible: root.isPrimary && root.hasPowerActions
            width: 1
            height: 12
        }

        // Barra TUI de energía (solo acciones soportadas por SDDM, con confirmación inline)
        Row {
            id: powerBar
            visible: root.isPrimary && root.hasPowerActions
            anchors.horizontalCenter: parent.horizontalCenter
            spacing: 8

            Rectangle {
                visible: root.canSuspend
                width: suspendText.implicitWidth + 18
                height: 26
                color: root.pendingPowerAction === "suspend" ? root.colSurface : root.colChipBg
                border.width: 1
                border.color: (root.pendingPowerAction === "suspend" || suspendMouse.containsMouse)
                    ? root.colAccent2 : root.colBorder
                radius: 0

                Text {
                    id: suspendText
                    anchors.centerIn: parent
                    text: "[ F5 SUSPENDER ]"
                    color: root.pendingPowerAction === "suspend" ? root.colAccent2 : root.colMuted
                    font.family: root.fontFamily
                    font.pixelSize: root.baseFontSize
                    renderType: Text.NativeRendering
                }

                MouseArea {
                    id: suspendMouse
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.requestPowerAction("suspend")
                }
            }

            Rectangle {
                visible: root.canReboot
                width: rebootText.implicitWidth + 18
                height: 26
                color: root.pendingPowerAction === "reboot" ? root.colSurface : root.colChipBg
                border.width: 1
                border.color: (root.pendingPowerAction === "reboot" || rebootMouse.containsMouse)
                    ? root.colAccent1 : root.colBorder
                radius: 0

                Text {
                    id: rebootText
                    anchors.centerIn: parent
                    text: "[ F6 REINICIAR ]"
                    color: root.pendingPowerAction === "reboot" ? root.colAccent1 : root.colMuted
                    font.family: root.fontFamily
                    font.pixelSize: root.baseFontSize
                    renderType: Text.NativeRendering
                }

                MouseArea {
                    id: rebootMouse
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.requestPowerAction("reboot")
                }
            }

            Rectangle {
                visible: root.canPowerOff
                width: powerOffText.implicitWidth + 18
                height: 26
                color: root.pendingPowerAction === "poweroff" ? root.colSurface : root.colChipBg
                border.width: 1
                border.color: (root.pendingPowerAction === "poweroff" || powerOffMouse.containsMouse)
                    ? root.colErrorBorder : root.colBorder
                radius: 0

                Text {
                    id: powerOffText
                    anchors.centerIn: parent
                    text: "[ F7 APAGAR ]"
                    color: root.pendingPowerAction === "poweroff" ? root.colErrorFg : root.colMuted
                    font.family: root.fontFamily
                    font.pixelSize: root.baseFontSize
                    renderType: Text.NativeRendering
                }

                MouseArea {
                    id: powerOffMouse
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.requestPowerAction("poweroff")
                }
            }
        }
    }
}
