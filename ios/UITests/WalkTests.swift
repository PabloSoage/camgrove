import XCTest

/// The app used as a person does, with the cameras of `camgrove demo` (ios/check.sh).
final class WalkTests: XCTestCase {
    private let app = XCUIApplication()
    private var problems = 0

    private func shot(_ name: String) {
        let folder = ProcessInfo.processInfo.environment["CHECK_DIR"] ?? NSTemporaryDirectory()
        let to = URL(fileURLWithPath: folder).appendingPathComponent("\(name).png")
        try? XCUIScreen.main.screenshot().pngRepresentation.write(to: to)
    }

    /// What there was when something was not as it should.
    override func record(_ issue: XCTIssue) {
        problems += 1
        shot("9-problem-\(problems)")
        let folder = ProcessInfo.processInfo.environment["CHECK_DIR"] ?? NSTemporaryDirectory()
        try? app.debugDescription.write(toFile: folder + "/9-problem-\(problems).txt", atomically: true, encoding: .utf8)
        super.record(issue)
    }

    private func type(_ text: String, in field: XCUIElement) {
        XCTAssert(field.waitForExistence(timeout: 20))
        focus(field)
        field.typeText(text)
    }

    /// Only what has the keyboard can be written in. Without a place it is first brought out from under the keyboard.
    private func focus(_ field: XCUIElement, at x: Double? = nil) {
        for n in 1...3 {
            if n > 1 { XCTContext.runActivity(named: "LOST TOUCH: \(field)") { _ in } }
            if let x { field.coordinate(withNormalizedOffset: .init(dx: x, dy: 0.5)).tap() } else { field.tap() }
            let ready = expectation(for: NSPredicate(format: "hasKeyboardFocus == true"), evaluatedWith: field)
            if XCTWaiter().wait(for: [ready], timeout: 10) == .completed { return }
        }
        XCTFail("\(field) cannot be written in")
    }

    /// A slow machine loses a touch now and then: whoever sees that nothing changed touches again.
    private func open(tab name: String) {
        let tab = app.tabBars.buttons[name]
        for _ in 0..<3 {
            tab.tap()
            let there = expectation(for: NSPredicate(format: "isSelected == true"), evaluatedWith: tab)
            if XCTWaiter().wait(for: [there], timeout: 5) == .completed { return }
        }
        XCTFail("\(name) does not open")
    }

    /// Touches something that opens another. A lost touch is given again, and the log says so.
    private func go(_ one: XCUIElement, to next: XCUIElement) {
        for n in 1...3 {
            if n > 1 { XCTContext.runActivity(named: "LOST TOUCH: \(one)") { _ in } }
            // It may have been late, and not lost.
            if n == 1 || one.isHittable { one.tap() }
            if next.waitForExistence(timeout: 20) { return }
        }
        XCTFail("\(one) does not open \(next)")
    }

    /// The phone offers to keep the password, over the app and in another program. Nothing can be touched until it has gone.
    private func notNow(waiting seconds: Int) {
        let phone = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        for _ in 0..<seconds {
            if let no = [phone, app].map({ $0.buttons["Not Now"].firstMatch }).first(where: \.exists) {
                no.tap()
                let gone = expectation(for: NSPredicate(format: "exists == false"), evaluatedWith: no)
                _ = XCTWaiter().wait(for: [gone], timeout: 10)
                break
            }
            sleep(1)
        }
        sleep(2)
    }

    /// A lost touch is given again, but not before asking the camera: if it had changed, the app was not saying so.
    private func turn(_ one: XCUIElement, to value: String) {
        func says(within seconds: TimeInterval) -> Bool {
            let there = expectation(for: NSPredicate(format: "value == %@", value), evaluatedWith: one)
            return XCTWaiter().wait(for: [there], timeout: seconds) == .completed
        }
        for _ in 0..<3 {
            one.tap()
            if says(within: 15) { return }
            app.swipeDown()
            if says(within: 8) { return XCTFail("\(one) had changed, and it was not seen") }
        }
        XCTFail("\(one) does not change to \(value)")
    }

    func testTheCamerasOfADemo() {
        // To see all that is wrong at once.
        continueAfterFailure = true
        app.launchArguments = ["-AppleLanguages", "(en)"]
        app.launch()
        app.buttons["Add an NVR or a camera"].firstMatch.tap()
        // Its QR, in a picture of the phone.
        let address = app.textFields["address"]
        let picture = app.images.matching(NSPredicate(format: "identifier == 'PXGGridLayout-Info' OR label BEGINSWITH 'Photo'")).firstMatch
        // While the pictures are still being put in their places, another one can be touched.
        for i in 0..<3 where address.value as? String != "95270000ABCDEFGH" {
            app.buttons["Look for it in a picture"].firstMatch.tap()
            XCTAssert(picture.waitForExistence(timeout: 30))
            sleep(UInt32(3 + 3 * i))
            shot("0-pictures")
            picture.coordinate(withNormalizedOffset: .init(dx: 0.5, dy: 0.5)).tap()
            let gone = expectation(for: NSPredicate(format: "exists == false"), evaluatedWith: picture)
            _ = XCTWaiter().wait(for: [gone], timeout: 60)
            let read = expectation(for: NSPredicate(format: "value == '95270000ABCDEFGH'"), evaluatedWith: address)
            _ = XCTWaiter().wait(for: [read], timeout: 10)
            shot("0-read-\(i)")
        }
        XCTAssertEqual(address.value as? String, "95270000ABCDEFGH")
        shot("0-read")
        focus(address, at: 0.95)
        address.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 16))
        type("127.0.0.1:9310", in: app.textFields["address"])
        type("secret", in: app.secureTextFields["password"])
        shot("1-add")
        app.swipeUp()
        app.buttons["add"].tap()

        let card = app.buttons.matching(NSPredicate(format: "identifier ENDSWITH '/0'")).firstMatch
        XCTAssert(card.waitForExistence(timeout: 30))
        notNow(waiting: 10)
        shot("2-cameras")
        let measured = app.staticTexts["measured"]
        go(card, to: measured)
        app.switches["Best quality"].tap()
        sleep(4)
        shot("3-live")
        XCTAssert(measured.label.contains("fps"), measured.label)
        app.buttons["Sound"].tap()
        sleep(2)
        app.buttons["Record in the camera"].tap()
        app.buttons["Closer"].press(forDuration: 1)
        sleep(1)
        shot("4-buttons")
        reach(app.buttons["Recordings"].firstMatch)
        app.buttons["Recordings"].firstMatch.tap()
        // The simulated ones record on the 1st and the 26th.
        app.datePickers.firstMatch.buttons.firstMatch.tap()
        let first = app.buttons.matching(NSPredicate(format: "label ENDSWITH ' 1' OR label ENDSWITH ' 1, Today'")).firstMatch
        XCTAssert(first.waitForExistence(timeout: 10))
        first.tap()
        app.coordinate(withNormalizedOffset: .init(dx: 0.5, dy: 0.95)).tap()
        let people = app.buttons["People: 1"].firstMatch
        XCTAssert(people.waitForExistence(timeout: 20))
        XCTAssert(app.buttons["Animals: 1"].exists && app.buttons["Motion: 1"].exists)
        shot("4b-recordings")
        people.tap()
        XCTAssert(app.staticTexts["Somebody"].firstMatch.waitForExistence(timeout: 10))
        XCTAssertFalse(app.staticTexts["An animal"].exists)
        shot("4c-people")
        app.navigationBars.buttons.element(boundBy: 0).tap()
        XCTAssert(measured.waitForExistence(timeout: 20))
        go(app.navigationBars.buttons.element(boundBy: 1), to: app.buttons["Picture"].firstMatch)
        shot("5-settings")
        go(app.buttons["Picture"].firstMatch, to: app.staticTexts["Quality of the recordings"].firstMatch)
        XCTAssert(app.staticTexts["Brightness"].firstMatch.waitForExistence(timeout: 20))
        shot("5b-picture")
        let hidden = app.descendants(matching: .any)["hidden"].firstMatch
        for _ in 0..<8 where !(hidden.exists && hidden.isHittable) { app.swipeUp() }
        app.swipeUp()
        let cover = app.switches["Cover a part"].firstMatch
        XCTAssert(cover.waitForExistence(timeout: 10))
        // Its middle is the name, which does not turn it.
        cover.coordinate(withNormalizedOffset: .init(dx: 0.92, dy: 0.5)).tap()
        hidden.coordinate(withNormalizedOffset: .init(dx: 0.55, dy: 0.2))
            .press(forDuration: 0.1, thenDragTo: hidden.coordinate(withNormalizedOffset: .init(dx: 0.9, dy: 0.7)))
        XCTAssert(app.staticTexts["1 of 4"].waitForExistence(timeout: 10))
        shot("5c-hidden")
        hidden.coordinate(withNormalizedOffset: .init(dx: 0.7, dy: 0.4)).tap()
        XCTAssert(app.staticTexts["0 of 4"].waitForExistence(timeout: 10))
        app.navigationBars.buttons.element(boundBy: 0).tap()
        app.navigationBars.buttons.element(boundBy: 0).tap()

        go(app.buttons["Siren in all"], to: app.buttons["Sound the siren"])
        shot("6-sirens")
        go(app.buttons["Sound the siren"], to: app.buttons["Stop the sirens"])
        app.buttons["Stop the sirens"].tap()

        let email = app.switches["E-mail alerts"].firstMatch
        XCTAssert(email.waitForExistence(timeout: 10))
        for to in ["1", "0", "1"] { turn(email, to: to) }
        shot("6b-email")

        open(tab: "Alerts")
        XCTAssert(app.cells.firstMatch.waitForExistence(timeout: 40), "no alert came")
        sleep(2)
        shot("7-alerts")

        // An NVR as well, next to the camera.
        open(tab: "Settings")
        go(app.buttons["Add another"].firstMatch, to: app.textFields["address"])
        type("127.0.0.1:9311", in: app.textFields["address"])
        type("secret", in: app.secureTextFields["password"])
        app.swipeUp()
        app.buttons["add"].tap()
        let manage = app.buttons["manage Yard"].firstMatch
        XCTAssert(manage.waitForExistence(timeout: 30))
        notNow(waiting: 5)
        shot("8-settings")
        go(manage, to: app.staticTexts["Cameras"].firstMatch)
        sleep(2)
        shot("8b-nvr")
        go(app.buttons["Remove from here: Yard 2"].firstMatch, to: app.alerts.buttons["Remove from here"])
        app.alerts.buttons["Remove from here"].tap()
        let back = app.buttons["Bring back"].firstMatch
        XCTAssert(back.waitForExistence(timeout: 15))
        back.tap()
        XCTAssert(app.buttons["Remove from here: Yard 2"].waitForExistence(timeout: 15))
        app.swipeUp()
        sleep(1)
        shot("8c-nvr")
        app.swipeDown()
        go(app.buttons["E-mail and FTP"].firstMatch, to: app.textFields["Server (SMTP)"].firstMatch)
        shot("8c2-mail")
        app.navigationBars.buttons.element(boundBy: 0).tap()
        rules()
        open(tab: "Cameras")
        XCTAssert(card.waitForExistence(timeout: 10))
        go(card, to: app.buttons["Detection"].firstMatch)
        go(app.buttons["Detection"].firstMatch, to: app.staticTexts["Animals"].firstMatch)
        XCTAssert(app.sliders["Alarm delay (seconds)"].firstMatch.waitForExistence(timeout: 20))
        shot("8d0-delay")
        let zone = app.descendants(matching: .any)["zone"].firstMatch
        for _ in 0..<6 where !zone.isHittable { app.swipeUp() }
        XCTAssert(zone.waitForExistence(timeout: 20))
        app.buttons["Ignore"].firstMatch.tap()
        zone.coordinate(withNormalizedOffset: .init(dx: 0.1, dy: 0.2))
            .press(forDuration: 0.1, thenDragTo: zone.coordinate(withNormalizedOffset: .init(dx: 0.9, dy: 0.2)))
        XCTAssert(app.buttons["As it was"].waitForExistence(timeout: 10))
        shot("8d-detection")
        app.swipeUp()
        sleep(1)
        shot("8e-detection")
        XCTAssertEqual(app.state, .runningForeground)
    }

    /// What is not in sight yet, further down.
    private func reach(_ one: XCUIElement) {
        for _ in 0..<8 where !(one.exists && one.isHittable) { app.swipeUp() }
        XCTAssert(one.exists && one.isHittable, "\(one) is not there")
    }

    func testANewVersionIsSaid() {
        app.launchArguments = ["-AppleLanguages", "(en)", "-sample_update", "9.0.0"]
        app.launch()
        XCTAssert(app.navigationBars["Update: 9.0.0"].waitForExistence(timeout: 30))
        XCTAssert(app.staticTexts["News\n- Better things"].exists)
        shot("9-update")
        app.buttons["Later"].firstMatch.tap()
        open(tab: "Settings")
        let line = app.buttons["updates"].firstMatch
        for _ in 0..<5 where !line.isHittable { app.swipeUp() }
        XCTAssert(line.label.contains("9.0.0"))
        shot("9b-update")
        line.tap()
        XCTAssert(app.navigationBars["Update: 9.0.0"].waitForExistence(timeout: 10))
    }

    /// A mode and a guard, made and taken away.
    private func rules() {
        for (new, name) in [("New mode", "Night"), ("New guard", "Yard at night")] {
            let button = app.buttons[new].firstMatch
            reach(button)
            go(button, to: app.textFields["name"])
            type(name + "\n", in: app.textFields["name"])
            if new == "New mode" {
                app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'E-mail alerts'")).firstMatch.tap()
                app.buttons["Turn on"].firstMatch.tap()
            }
            shot("8f-\(name.prefix(5))")
            let save = app.buttons["save"]
            reach(save)
            save.tap()
            let made = app.buttons[name].firstMatch
            XCTAssert(made.waitForExistence(timeout: 15), "\(name) is not kept")
        }
        shot("8g-rules")
        let made = app.buttons["Yard at night"].firstMatch
        reach(made)
        go(made, to: app.navigationBars["Yard at night"])
        let remove = app.buttons["Remove"].firstMatch
        reach(remove)
        shot("8h-guard")
        go(remove, to: app.alerts.buttons["Remove"])
        app.alerts.buttons["Remove"].tap()
        XCTAssert(app.buttons["New guard"].firstMatch.waitForExistence(timeout: 15))
        XCTAssertFalse(made.exists)
    }
}
