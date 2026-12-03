import Foundation

enum SoundpackKind: String, Codable, CaseIterable {
    case keyboard
    case mouse
}

enum SoundpackSource: String, Codable {
    case builtin = "Built-in"
    case thockstar = "Thockstar"
    case mechvibesUser = "Mechvibes"
    case mechvibesApp = "Mechvibes Built-in"
}

struct SoundpackDescriptor: Identifiable, Hashable, Codable {
    let id: String
    let name: String
    let author: String
    let description: String
    let kind: SoundpackKind
    let source: SoundpackSource
    let directoryPath: String? // nil for built-in procedural pack
    let tags: [String]

    var isDeletable: Bool {
        (source == .thockstar || source == .mechvibesUser) && directoryPath != nil
    }
}

final class SoundpackManager {
    static let shared = SoundpackManager()

    private let fm = FileManager.default

    var thockstarPacksRoot: URL {
        let base = fm.urls(for: .applicationSupportDirectory, in: .userDomainMask).first!
        return base.appendingPathComponent("Thockstar/soundpacks", isDirectory: true)
    }

    func ensureDirectories() {
        for kind in SoundpackKind.allCases {
            let dir = thockstarPacksRoot.appendingPathComponent(kind.rawValue, isDirectory: true)
            try? fm.createDirectory(at: dir, withIntermediateDirectories: true)
        }
    }

    /// Discovers built-in, Thockstar-imported, and existing Mechvibes soundpacks automatically!
    func discoverAll() -> (keyboard: [SoundpackDescriptor], mouse: [SoundpackDescriptor]) {
        ensureDirectories()

        var kbPacks: [SoundpackDescriptor] = [
            SoundpackDescriptor(
                id: "builtin-thockstar-tactile",
                name: "Studio Tactile (Built-in)",
                author: "Thockstar",
                description: "8× multi-sampled resonant tactile switches with distinct Space, Enter & Backspace plus soft key-up.",
                kind: .keyboard,
                source: .builtin,
                directoryPath: nil,
                tags: ["multi-sample", "thock", "studio"]
            )
        ]

        var mousePacks: [SoundpackDescriptor] = [
            SoundpackDescriptor(
                id: "builtin-thockstar-microswitch",
                name: "Studio Microswitch (Built-in)",
                author: "Thockstar",
                description: "4× multi-sampled crisp microswitch press and release clicks.",
                kind: .mouse,
                source: .builtin,
                directoryPath: nil,
                tags: ["multi-sample", "crisp", "studio"]
            )
        ]

        let appSupport = fm.urls(for: .applicationSupportDirectory, in: .userDomainMask).first!
        var searchRoots: [(URL, SoundpackSource)] = [
            (thockstarPacksRoot, .thockstar),
        ]
        if let bundled = Bundle.main.resourceURL?.appendingPathComponent("Soundpacks", isDirectory: true) {
            searchRoots.append((bundled, .builtin))
        }
        searchRoots.append((appSupport.appendingPathComponent("mechvibes/soundpacks", isDirectory: true), .mechvibesUser))
        searchRoots.append((URL(fileURLWithPath: "/Applications/Mechvibes.app/Contents/Resources/soundpacks"), .mechvibesApp))

        var seenIds = Set<String>(kbPacks.map(\.id) + mousePacks.map(\.id))

        for (root, source) in searchRoots {
            for kind in SoundpackKind.allCases {
                let kindDir = root.appendingPathComponent(kind.rawValue, isDirectory: true)
                guard let entries = try? fm.contentsOfDirectory(
                    at: kindDir,
                    includingPropertiesForKeys: [.isDirectoryKey],
                    options: [.skipsHiddenFiles]
                ) else { continue }

                for entry in entries {
                    guard let desc = parsePackDirectory(entry, kind: kind, source: source) else { continue }
                    if !seenIds.contains(desc.id) {
                        seenIds.insert(desc.id)
                        if kind == .keyboard {
                            kbPacks.append(desc)
                        } else {
                            mousePacks.append(desc)
                        }
                    }
                }
            }
        }

        // Keep Built-in first, then user packs, then Mechvibes built-in sorted alphabetically
        let sortFn: (SoundpackDescriptor, SoundpackDescriptor) -> Bool = { a, b in
            let rank: (SoundpackSource) -> Int = {
                switch $0 {
                case .builtin: return 0
                case .thockstar: return 1
                case .mechvibesUser: return 2
                case .mechvibesApp: return 3
                }
            }
            if rank(a.source) != rank(b.source) {
                return rank(a.source) < rank(b.source)
            }
            return a.name.localizedCaseInsensitiveCompare(b.name) == .orderedAscending
        }

        kbPacks.sort(by: sortFn)
        mousePacks.sort(by: sortFn)
        return (kbPacks, mousePacks)
    }

    /// Imports a Mechvibes `.zip` archive or pack folder into `~/Library/Application Support/Thockstar/soundpacks/`.
    func importPack(from url: URL) throws -> SoundpackDescriptor {
        ensureDirectories()

        let tempDir = fm.temporaryDirectory.appendingPathComponent("thockstar-import-\(UUID().uuidString)", isDirectory: true)
        try fm.createDirectory(at: tempDir, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: tempDir) }

        var isDir: ObjCBool = false
        guard fm.fileExists(atPath: url.path, isDirectory: &isDir) else {
            throw NSError(domain: "Thockstar", code: 1, userInfo: [NSLocalizedDescriptionKey: "File not found."])
        }

        let sourcePackDir: URL
        if isDir.boolValue {
            sourcePackDir = url
        } else if url.pathExtension.lowercased() == "zip" {
            let proc = Process()
            proc.executableURL = URL(fileURLWithPath: "/usr/bin/ditto")
            proc.arguments = ["-xk", url.path, tempDir.path]
            try proc.run()
            proc.waitUntilExit()
            guard proc.terminationStatus == 0 else {
                throw NSError(domain: "Thockstar", code: 2, userInfo: [NSLocalizedDescriptionKey: "Failed to unzip archive."])
            }
            guard let found = findConfigDir(in: tempDir) else {
                throw NSError(domain: "Thockstar", code: 3, userInfo: [NSLocalizedDescriptionKey: "No config.json found inside zip."])
            }
            sourcePackDir = found
        } else {
            throw NSError(domain: "Thockstar", code: 4, userInfo: [NSLocalizedDescriptionKey: "Drop a Mechvibes .zip or soundpack folder."])
        }

        guard let kind = inferKind(from: sourcePackDir),
              let parsed = parsePackDirectory(sourcePackDir, kind: kind, source: .thockstar) else {
            throw NSError(domain: "Thockstar", code: 5, userInfo: [NSLocalizedDescriptionKey: "Invalid Mechvibes config.json."])
        }

        let sanitizedID = parsed.id.replacingOccurrences(of: "/", with: "_")
        let destDir = thockstarPacksRoot
            .appendingPathComponent(kind.rawValue, isDirectory: true)
            .appendingPathComponent(sanitizedID, isDirectory: true)

        if fm.fileExists(atPath: destDir.path) {
            try fm.removeItem(at: destDir)
        }
        try fm.copyItem(at: sourcePackDir, to: destDir)

        return SoundpackDescriptor(
            id: parsed.id,
            name: parsed.name,
            author: parsed.author,
            description: parsed.description,
            kind: kind,
            source: .thockstar,
            directoryPath: destDir.path,
            tags: parsed.tags
        )
    }

    /// Downloads & imports a soundpack from a Mechvibes website URL (`mechvibes.com/sound-packs/...`),
    /// a Mechvibes pack ID (`mv-...`), or any direct `.zip` URL.
    func importPackFromURLString(_ raw: String) async throws -> SoundpackDescriptor {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            throw NSError(domain: "Thockstar", code: 10, userInfo: [NSLocalizedDescriptionKey: "Paste a Mechvibes URL or .zip link."])
        }

        let downloadURL = try await resolveDownloadURL(from: trimmed)

        var req = URLRequest(url: downloadURL)
        req.setValue("Thockstar/0.1", forHTTPHeaderField: "User-Agent")
        let (tempFileURL, resp) = try await URLSession.shared.download(for: req)
        if let http = resp as? HTTPURLResponse, !(200...299).contains(http.statusCode) {
            throw NSError(domain: "Thockstar", code: 11, userInfo: [NSLocalizedDescriptionKey: "Download failed (HTTP \(http.statusCode))."])
        }

        let zipURL = fm.temporaryDirectory.appendingPathComponent("thockstar-url-\(UUID().uuidString).zip")
        try? fm.removeItem(at: zipURL)
        try fm.moveItem(at: tempFileURL, to: zipURL)
        defer { try? fm.removeItem(at: zipURL) }

        return try importPack(from: zipURL)
    }

    /// Moves a user-installed soundpack folder to Trash.
    func deletePack(_ pack: SoundpackDescriptor) throws {
        guard pack.isDeletable, let path = pack.directoryPath else {
            throw NSError(domain: "Thockstar", code: 20, userInfo: [NSLocalizedDescriptionKey: "Built-in soundpacks cannot be deleted."])
        }
        let url = URL(fileURLWithPath: path)
        try fm.trashItem(at: url, resultingItemURL: nil)
    }

    private func resolveDownloadURL(from input: String) async throws -> URL {
        // 1. Direct Mechvibes pack ID like `mv-3371dae529554e6fbd73cbe2a17c1b5c`
        if input.hasPrefix("mv-"), !input.contains("/") {
            return URL(string: "https://mechvibes.com/api/sound-packs/\(input)/download")!
        }

        guard let url = URL(string: input) else {
            throw NSError(domain: "Thockstar", code: 12, userInfo: [NSLocalizedDescriptionKey: "Invalid URL."])
        }

        let host = (url.host ?? "").lowercased()
        let path = url.path

        // 2. Direct .zip or direct mechvibes download endpoint
        if path.lowercased().hasSuffix(".zip") || path.contains("/api/sound-packs/") && path.hasSuffix("/download") {
            return url
        }

        // 3. mechvibes.com pack page URL -> extract `mv-...` ID from URL or page HTML
        if host.contains("mechvibes.com") {
            if let range = input.range(of: #"mv-[a-f0-9]{16,}"#, options: .regularExpression) {
                let id = String(input[range])
                return URL(string: "https://mechvibes.com/api/sound-packs/\(id)/download")!
            }
            var req = URLRequest(url: url)
            req.setValue("Thockstar/0.1", forHTTPHeaderField: "User-Agent")
            let (data, _) = try await URLSession.shared.data(for: req)
            if let html = String(data: data, encoding: .utf8) {
                if let range = html.range(of: #"/api/sound-packs/[^"'\\s]+/download"#, options: .regularExpression) {
                    let dlPath = String(html[range])
                    if let resolved = URL(string: "https://mechvibes.com\(dlPath)") {
                        return resolved
                    }
                }
                if let range = html.range(of: #"mv-[a-f0-9]{16,}"#, options: .regularExpression) {
                    let id = String(html[range])
                    return URL(string: "https://mechvibes.com/api/sound-packs/\(id)/download")!
                }
            }
            throw NSError(domain: "Thockstar", code: 13, userInfo: [NSLocalizedDescriptionKey: "Could not find soundpack download link on that Mechvibes page."])
        }

        return url
    }

    private func findConfigDir(in root: URL) -> URL? {
        if fm.fileExists(atPath: root.appendingPathComponent("config.json").path) {
            return root
        }
        guard let enumerator = fm.enumerator(at: root, includingPropertiesForKeys: nil) else { return nil }
        for case let fileURL as URL in enumerator {
            if fileURL.lastPathComponent == "config.json" && !fileURL.path.contains("__MACOSX") {
                return fileURL.deletingLastPathComponent()
            }
        }
        return nil
    }

    private func inferKind(from dir: URL) -> SoundpackKind? {
        let cfg = dir.appendingPathComponent("config.json")
        guard let data = try? Data(contentsOf: cfg),
              let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            return nil
        }
        if let defs = json["definitions"] as? [String: Any] {
            if defs.keys.contains(where: { $0.hasPrefix("Mouse") }) {
                return .mouse
            }
            return .keyboard
        }
        if json["defines"] is [String: Any] {
            return .keyboard
        }
        return nil
    }

    private func parsePackDirectory(_ dir: URL, kind: SoundpackKind, source: SoundpackSource) -> SoundpackDescriptor? {
        let cfg = dir.appendingPathComponent("config.json")
        guard fm.fileExists(atPath: cfg.path),
              let data = try? Data(contentsOf: cfg),
              let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            return nil
        }
        let id = (json["id"] as? String) ?? dir.lastPathComponent
        let name = (json["name"] as? String) ?? dir.lastPathComponent
        let author = (json["author"] as? String) ?? "Community"
        let desc = (json["description"] as? String) ?? ""
        let tags = (json["tags"] as? [String]) ?? []
        return SoundpackDescriptor(
            id: id,
            name: name,
            author: author,
            description: desc,
            kind: kind,
            source: source,
            directoryPath: dir.path,
            tags: tags
        )
    }
}
