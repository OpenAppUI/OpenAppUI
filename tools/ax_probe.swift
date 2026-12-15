// AX probe for the CodeEditor smoke app — walks the REAL AXUIElement tree
// (the same API VoiceOver uses) and reports whether the editor exposes
// live text semantics. Run:  swift tools/ax_probe.swift
// (grant Accessibility permission to your terminal when prompted)
import ApplicationServices
import AppKit

guard let app = NSWorkspace.shared.runningApplications.first(where: {
    $0.bundleIdentifier == "dev.openapp.code-editor-smoke"
}) else {
    print("FAIL: CodeEditor (dev.openapp.code-editor-smoke) is not running")
    exit(1)
}
print("pid: \(app.processIdentifier)")
let axApp = AXUIElementCreateApplication(app.processIdentifier)

func attr(_ el: AXUIElement, _ name: String) -> CFTypeRef? {
    var v: CFTypeRef?
    return AXUIElementCopyAttributeValue(el, name as CFString, &v) == .success ? v : nil
}
func children(_ el: AXUIElement) -> [AXUIElement] {
    (attr(el, kAXChildrenAttribute) as? [AXUIElement]) ?? []
}
func role(_ el: AXUIElement) -> String {
    (attr(el, kAXRoleAttribute) as? String) ?? "<no role>"
}

func findTextArea(_ el: AXUIElement, depth: Int = 0) -> AXUIElement? {
    if role(el) == kAXTextAreaRole as String { return el }
    if depth > 12 { return nil }
    for c in children(el) {
        if let hit = findTextArea(c, depth: depth + 1) { return hit }
    }
    return nil
}

// Dump the element hierarchy (roles only) so ghost/unknown elements show.
func dump(_ el: AXUIElement, _ indent: String = "") {
    let r = role(el)
    let n = (attr(el, kAXNumberOfCharactersAttribute) as? Int).map { " chars=\($0)" } ?? ""
    print("\(indent)\(r)\(n)")
    if indent.count < 12 { for c in children(el) { dump(c, indent + "  ") } }
}
print("── hierarchy ──")
dump(axApp)

guard let ta = findTextArea(axApp) else {
    print("FAIL: no AXTextArea element found — the editor node is missing or mis-rolled")
    exit(1)
}
print("── text area ──")
print("AXNumberOfCharacters:", attr(ta, kAXNumberOfCharactersAttribute) ?? "MISSING")
print("AXSelectedTextRange:", attr(ta, kAXSelectedTextRangeAttribute) ?? "MISSING")
print("AXInsertionPointLineNumber:", attr(ta, kAXInsertionPointLineNumberAttribute) ?? "MISSING")
var line2: CFTypeRef?
var idx = 2
let param = AXValueCreate(.cgPoint, &idx) // placeholder; real param below
_ = param
var lineNum = 2
if let numRef = AXValueCreate(.illegal, &lineNum) { _ = numRef }
// Parameterized: AXRangeForLine of line 2
var lineParam: CFTypeRef = 2 as CFNumber
if AXUIElementCopyParameterizedAttributeValue(
    ta, "AXRangeForLine" as CFString, lineParam, &line2) == .success {
    print("AXRangeForLine(2):", line2 ?? "nil")
} else {
    print("AXRangeForLine(2): MISSING (parameterized text attrs not exposed)")
}
