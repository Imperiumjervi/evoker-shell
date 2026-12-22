// Vista previa interactiva de Evoker SDDM con Qt6 (`qml6 sddm/preview/Preview.qml`).
// Contraseña de prueba: "evoker" (cualquier otra dispara fallo PAM y faillock tras 3 intentos).

import QtQuick 2.15
import QtQuick.Window 2.15
import "../evoker" as EvokerTheme

Window {
    id: previewWin
    width: 1280
    height: 760
    visible: true
    title: "Evoker SDDM — Vista previa interactiva (clave demo: evoker)"
    color: "#11161D"

    property var loadedPalette: ({})

    // Carga opcional de paleta activa generada por scripts/install-sddm.sh --preview
    Component.onCompleted: {
        var req = new XMLHttpRequest()
        req.open("GET", "preview-palette.json", false)
        try {
            req.send()
            if (req.status === 0 || req.status === 200) {
                if (req.responseText && req.responseText.trim().length > 0) {
                    loadedPalette = JSON.parse(req.responseText)
                }
            }
        } catch (e) {
            loadedPalette = {}
        }
    }

    QtObject {
        id: mockSddm
        property string hostName: "gentoo"
        property bool canSuspend: true
        property bool canReboot: true
        property bool canPowerOff: true
        signal loginSucceeded()
        signal loginFailed()
        signal informationMessage(string message)

        function login(user, password, sessionIndex) {
            authDelay.pendingPassword = password
            authDelay.restart()
        }
        function suspend() {
            informationMessage("DEMO: SUSPEND INVOCADO")
        }
        function reboot() {
            informationMessage("DEMO: REBOOT INVOCADO")
        }
        function powerOff() {
            informationMessage("DEMO: POWEROFF INVOCADO")
        }
    }

    Timer {
        id: authDelay
        interval: 450
        repeat: false
        property string pendingPassword: ""
        onTriggered: {
            if (pendingPassword === "evoker") {
                mockSddm.loginSucceeded()
                mockSddm.informationMessage("ACCESO DEMO CONCEDIDO")
            } else {
                mockSddm.loginFailed()
            }
        }
    }

    ListModel {
        id: mockUsers
        property int lastIndex: 0
        property string lastUser: "ltar"
        ListElement { name: "ltar"; realName: "L T A R" }
        ListElement { name: "jeffer"; realName: "Jeffer" }
    }

    ListModel {
        id: mockSessions
        property int lastIndex: 0
        ListElement { name: "Niri"; file: "niri.desktop" }
        ListElement { name: "Niri (Wayland)"; file: "niri-wayland.desktop" }
    }

    QtObject {
        id: mockKeyboard
        property bool capsLock: false
    }

    EvokerTheme.Main {
        id: greeter
        anchors.fill: parent
        sddmApi: mockSddm
        usersApi: mockUsers
        sessionsApi: mockSessions
        keyboardApi: mockKeyboard
        configApi: previewWin.loadedPalette
        isPrimary: true
    }
}
