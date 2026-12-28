import XCTest

/// Toques de verdad en la app de Cúmulo del simulador, leídos de un guion
/// (`sim.mjs touch`), un paso por línea. Las coordenadas son puntos de
/// pantalla; un nombre es el que lee VoiceOver.
///
///   tap x y · doubletap x y · press x y [segundos] · pinch escala
///   drag x1 y1 x2 y2 [velocidad] [espera]
///   touch nombre            lo que se llame así, de la app o del sistema
///   springboard nombre      lo mismo, fuera de la app (sus permisos)
///   type texto · enter · wait segundos · rotate portrait|left|right
///   shot nombre · home · activate · lock (dos veces: enciende la pantalla)
///   see nombre              falla si no aparece en cinco segundos
///   gone nombre             falla si sigue ahí
///   list                    los nombres de lo que hay en pantalla
///   systemlist              lo mismo, de iOS (la pantalla de bloqueo)
///   audit nombre            la auditoría de accesibilidad de Xcode
final class Steps: XCTestCase {
  private let work = ProcessInfo.processInfo.environment["CUMULO_SIM_DIR"] ?? "/tmp/cumulo-ios-sim"

  /// Una foto fija: preguntar elemento a elemento falla si la pantalla cambia.
  private func list(_ element: XCUIElementSnapshot, into log: inout String) {
    if !element.label.isEmpty {
      let f = element.frame
      log += "  \(element.label.prefix(80)) [\(Int(f.minX)) \(Int(f.minY)) \(Int(f.width))x\(Int(f.height))]\n"
    }
    for child in element.children { list(child, into: &log) }
  }

  func testSteps() throws {
    let script = try String(contentsOfFile: "\(work)/steps.txt", encoding: .utf8)
    let app = XCUIApplication(bundleIdentifier: "es.dabi.o2cloud")
    let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
    app.activate()
    var log = ""
    defer { try? log.write(toFile: "\(work)/steps.log", atomically: true, encoding: .utf8) }

    func point(_ x: Double, _ y: Double) -> XCUICoordinate {
      app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: x, dy: y))
    }
    func query(_ name: String, in owner: XCUIApplication) -> XCUIElementQuery {
      owner.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH %@", name))
    }
    func named(_ name: String, in owner: XCUIApplication) -> XCUIElement { query(name, in: owner).firstMatch }
    func all(_ name: String, in owner: XCUIApplication) -> [XCUIElement] {
      query(name, in: owner).allElementsBoundByIndex
    }

    for raw in script.split(separator: "\n") {
      let line = raw.trimmingCharacters(in: .whitespaces)
      if line.isEmpty || line.hasPrefix("#") { continue }
      let parts = line.split(separator: " ", maxSplits: 1).map(String.init)
      let rest = parts.count > 1 ? parts[1] : ""
      let n = rest.split(separator: " ").compactMap { Double($0) }
      switch parts[0] {
      case "tap": point(n[0], n[1]).tap()
      case "doubletap": point(n[0], n[1]).doubleTap()
      case "press": point(n[0], n[1]).press(forDuration: n.count > 2 ? n[2] : 0.8)
      case "pinch": app.pinch(withScale: n[0], velocity: n.count > 1 ? n[1] : (n[0] < 1 ? -1 : 1))
      case "drag":
        point(n[0], n[1]).press(
          forDuration: 0.05, thenDragTo: point(n[2], n[3]),
          withVelocity: XCUIGestureVelocity(n.count > 4 ? n[4] : 600), thenHoldForDuration: n.count > 5 ? n[5] : 0)
      case "touch", "springboard":
        let owner = parts[0] == "touch" ? app : springboard
        let first = named(rest, in: owner)
        guard first.waitForExistence(timeout: 5) else {
          log += "FALTA \(rest)\n"
          XCTFail("no aparece: \(rest)")
          return
        }
        // El de encima: debajo de una hoja puede quedar otro que se llame igual.
        let element = all(rest, in: owner).last { $0.isHittable } ?? first
        if element.isHittable {
          element.tap()
        } else {
          element.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
        }
      case "see":
        if !named(rest, in: app).waitForExistence(timeout: 5) {
          log += "FALTA \(rest)\n"
          XCTFail("no aparece: \(rest)")
        }
      case "gone":
        if named(rest, in: app).exists {
          log += "SOBRA \(rest)\n"
          XCTFail("sigue ahí: \(rest)")
        }
      case "type": app.typeText(rest)
      case "enter": app.typeText("\n")
      case "wait": Thread.sleep(forTimeInterval: n.first ?? 1)
      case "rotate":
        XCUIDevice.shared.orientation = rest == "left" ? .landscapeLeft : rest == "right" ? .landscapeRight : .portrait
      case "shot":
        try XCUIScreen.main.screenshot().pngRepresentation.write(to: URL(fileURLWithPath: "\(work)/shots/\(rest).png"))
      case "home": XCUIDevice.shared.press(.home)
      case "activate": app.activate()
      case "lock":
        // El botón lateral no está en la interfaz pública de XCUITest.
        XCUIDevice.shared.perform(NSSelectorFromString("pressLockButton"))
      case "systemlist": list(try springboard.snapshot(), into: &log)
      case "list": list(try app.snapshot(), into: &log)
      case "audit":
        try app.performAccessibilityAudit { issue in
          let element = issue.element
          log += "  AUDIT \(rest): \(issue.compactDescription) — \(element?.label.prefix(60) ?? "?") \(element?.frame.debugDescription ?? "")\n"
          return true
        }
      default: log += "? "
      }
      log += "ok \(line)\n"
    }
  }
}
