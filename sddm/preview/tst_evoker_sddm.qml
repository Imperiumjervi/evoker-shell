import QtQuick 2.15
import QtTest 1.15
import "../evoker" as EvokerTheme

Item {
    id: suiteRoot
    width: 1366
    height: 768

    QtObject {
        id: fakeSddm
        property string hostName: "thinkpad"
        property bool canSuspend: true
        property bool canReboot: true
        property bool canPowerOff: true

        property string lastLoginUser: ""
        property string lastLoginPassword: ""
        property int lastLoginSession: -1
        property int loginCalls: 0
        property int suspendCalls: 0
        property int rebootCalls: 0
        property int powerOffCalls: 0

        signal loginSucceeded()
        signal loginFailed()
        signal informationMessage(string message)

        function reset() {
            lastLoginUser = ""
            lastLoginPassword = ""
            lastLoginSession = -1
            loginCalls = 0
            suspendCalls = 0
            rebootCalls = 0
            powerOffCalls = 0
        }

        function login(user, password, sessionIndex) {
            loginCalls += 1
            lastLoginUser = user
            lastLoginPassword = password
            lastLoginSession = sessionIndex
        }
        function suspend() { suspendCalls += 1 }
        function reboot() { rebootCalls += 1 }
        function powerOff() { powerOffCalls += 1 }
    }

    ListModel {
        id: fakeUsers
        property int lastIndex: 0
        property string lastUser: "ltar"
        ListElement { name: "ltar"; realName: "L T A R" }
        ListElement { name: "jeffer"; realName: "Jeffer" }
    }

    ListModel {
        id: fakeSessions
        property int lastIndex: -1
        ListElement { name: "Plasma"; file: "plasma.desktop" }
        ListElement { name: "Niri"; file: "niri.desktop" }
    }

    QtObject {
        id: fakeKeyboard
        property bool capsLock: false
    }

    property var customPalette: ({
        bg: "#141610",
        surface: "#212419",
        chip_bg: "#0C0D09",
        border: "#79815F",
        fg: "#E9EAE6",
        muted: "#A6AB96",
        accent1: "#BBD175",
        accent2: "#80D08E",
        error_border: "#E5534B",
        error_fg: "#F28B94",
        font_family: "JetBrains Mono",
        font_size: "11",
        preferred_session: "niri"
    })

    EvokerTheme.Main {
        id: primaryView
        width: 1366
        height: 768
        sddmApi: fakeSddm
        usersApi: fakeUsers
        sessionsApi: fakeSessions
        keyboardApi: fakeKeyboard
        configApi: suiteRoot.customPalette
        isPrimary: true
    }

    EvokerTheme.Main {
        id: secondaryView
        width: 1366
        height: 768
        visible: false
        sddmApi: fakeSddm
        usersApi: fakeUsers
        sessionsApi: fakeSessions
        keyboardApi: fakeKeyboard
        configApi: suiteRoot.customPalette
        isPrimary: false
    }

    TestCase {
        name: "EvokerSddmTheme"
        when: windowShown

        function init() {
            fakeSddm.reset()
            fakeKeyboard.capsLock = false
            primaryView.handleLoginSucceeded()
            primaryView.pendingPowerAction = ""
            primaryView.resolveInitialIndices()
            primaryView.focusPassword()
        }

        function test_dynamic_palette_and_preferred_session() {
            compare(String(primaryView.colBg).toUpperCase(), "#141610")
            compare(String(primaryView.colSurface).toUpperCase(), "#212419")
            compare(String(primaryView.colChipBg).toUpperCase(), "#0C0D09")
            compare(String(primaryView.colAccent1).toUpperCase(), "#BBD175")
            compare(String(primaryView.colAccent2).toUpperCase(), "#80D08E")
            // preferred_session = "niri" debe elegir el índice 1 ("Niri") cuando lastIndex == -1
            compare(primaryView.currentSessionIndex, 1)
            compare(primaryView.activeSessionName, "Niri")
            compare(primaryView.activeUsername, "ltar")
            compare(primaryView.identityLine, "ltar@thinkpad · Niri · sddm")
        }

        function test_six_visual_states_and_faillock() {
            // 1. REPOSO
            compare(primaryView.visualState, "Idle")
            compare(primaryView.badgeLabel, "REPOSO")

            // 2. BLOQ MAYÚS
            fakeKeyboard.capsLock = true
            compare(primaryView.visualState, "CapsLock")
            compare(primaryView.badgeLabel, "BLOQ MAYÚS")
            fakeKeyboard.capsLock = false

            // 3. ESCRIBIENDO + 4. AUTENTICANDO
            keyClick(Qt.Key_A)
            keyClick(Qt.Key_B)
            compare(primaryView.visualState, "Typing")
            compare(primaryView.badgeLabel, "ESCRIBIENDO")

            keyClick(Qt.Key_Return)
            compare(fakeSddm.loginCalls, 1)
            compare(fakeSddm.lastLoginUser, "ltar")
            compare(fakeSddm.lastLoginPassword, "ab")
            compare(fakeSddm.lastLoginSession, 1)
            compare(primaryView.visualState, "Authenticating")
            compare(primaryView.badgeLabel, "AUTENTICANDO")

            // 5. INCORRECTA (fallo 1 y 2)
            fakeSddm.loginFailed()
            compare(primaryView.visualState, "Incorrect")
            compare(primaryView.badgeLabel, "INCORRECTA")
            compare(primaryView.failedAttempts, 1)

            keyClick(Qt.Key_X)
            keyClick(Qt.Key_Return)
            fakeSddm.loginFailed()
            compare(primaryView.failedAttempts, 2)
            compare(primaryView.visualState, "Incorrect")

            // 6. ESPERA / FAILLOCK (fallo 3 -> 15 s)
            keyClick(Qt.Key_Y)
            keyClick(Qt.Key_Return)
            fakeSddm.loginFailed()
            compare(primaryView.failedAttempts, 3)
            compare(primaryView.visualState, "Faillock")
            compare(primaryView.badgeLabel, "ESPERA")
            compare(primaryView.lockoutRemainingSecs, 15)
        }

        function test_user_session_switching_and_ctrl_u() {
            primaryView.cycleUser(1)
            compare(primaryView.activeUsername, "jeffer")
            primaryView.cycleSession(1)
            compare(primaryView.activeSessionName, "Plasma")

            keyClick(Qt.Key_P)
            compare(primaryView.visualState, "Typing")
            keyClick(Qt.Key_U, Qt.ControlModifier)
            compare(primaryView.visualState, "Idle")
        }

        function test_power_actions_require_inline_confirmation() {
            keyClick(Qt.Key_F6)
            compare(primaryView.pendingPowerAction, "reboot")
            compare(fakeSddm.rebootCalls, 0)

            // Esc cancela sin reiniciar
            keyClick(Qt.Key_Escape)
            compare(primaryView.pendingPowerAction, "")
            compare(fakeSddm.rebootCalls, 0)

            // F6 + Enter confirma
            keyClick(Qt.Key_F6)
            keyClick(Qt.Key_Return)
            compare(fakeSddm.rebootCalls, 1)
            compare(primaryView.pendingPowerAction, "")
        }

        function test_secondary_monitor_hides_login_card() {
            compare(secondaryView.isPrimary, false)
            verify(secondaryView.clockTimeText.length === 5)
            verify(secondaryView.clockDateText.indexOf("·") !== -1)
        }
    }
}
