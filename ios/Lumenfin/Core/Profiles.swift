import CommonCrypto
import Foundation
import Security

public enum ProfileError: LocalizedError, Sendable, Equatable {
    case invalidProfileId(String)
    case invalidProfileName(String)
    case invalidPinCode
    case invalidPinHash(String)
    case randomGenerationFailed
    case keyDerivationFailed

    public var errorDescription: String? {
        switch self {
        case .invalidProfileId(let message):
            return message
        case .invalidProfileName(let message):
            return message
        case .invalidPinCode:
            return "PIN must be exactly 4 digits."
        case .invalidPinHash(let message):
            return message
        case .randomGenerationFailed:
            return "Cannot access OS random number generator."
        case .keyDerivationFailed:
            return "Cannot derive PIN hash."
        }
    }
}

public struct ProfileId: Hashable, Codable, Sendable, Identifiable, CustomStringConvertible {
    public static let mainRawValue = "main"
    public static let main = ProfileId(unchecked: mainRawValue)

    public let rawValue: String

    public var id: String { rawValue }
    public var description: String { rawValue }

    private init(unchecked rawValue: String) {
        self.rawValue = rawValue
    }

    public init(_ raw: String) throws {
        try Self.validate(raw)
        self.rawValue = raw
    }

    public static func parse(_ raw: String) throws -> ProfileId {
        try ProfileId(raw)
    }

    public static func generate() -> ProfileId {
        var bytes = [UInt8](repeating: 0, count: 8)
        let status = SecRandomCopyBytes(kSecRandomDefault, bytes.count, &bytes)
        if status != errSecSuccess {
            var rng = SystemRandomNumberGenerator()
            for index in bytes.indices {
                bytes[index] = UInt8.random(in: 0...UInt8.max, using: &rng)
            }
        }
        return ProfileId(unchecked: "prof_\(ProfileCrypto.bytesToHex(bytes))")
    }

    private static func validate(_ raw: String) throws {
        let utf8 = raw.utf8
        if utf8.isEmpty || utf8.count > 64 {
            throw ProfileError.invalidProfileId("Profile ID must be between 1 and 64 characters.")
        }
        for byte in utf8 {
            let isDigit = byte >= 0x30 && byte <= 0x39
            let isUpper = byte >= 0x41 && byte <= 0x5A
            let isLower = byte >= 0x61 && byte <= 0x7A
            let isDashOrUnderscore = byte == 0x2D || byte == 0x5F
            if !(isDigit || isUpper || isLower || isDashOrUnderscore) {
                throw ProfileError.invalidProfileId(
                    "Profile ID may contain only ASCII letters, digits, hyphens, and underscores."
                )
            }
        }
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        let raw = try container.decode(String.self)
        do {
            try Self.validate(raw)
        } catch {
            throw DecodingError.dataCorruptedError(
                in: container,
                debugDescription: error.localizedDescription
            )
        }
        self.rawValue = raw
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.singleValueContainer()
        try container.encode(rawValue)
    }
}

public enum ProfileAvatarColor: String, CaseIterable, Codable, Sendable, Identifiable {
    case accent
    case ocean
    case emerald
    case amber
    case rose
    case cyan
    case indigo
    case slate

    public var id: String { rawValue }

    public var label: String {
        switch self {
        case .accent: return "Accent"
        case .ocean: return "Ocean"
        case .emerald: return "Emerald"
        case .amber: return "Amber"
        case .rose: return "Rose"
        case .cyan: return "Cyan"
        case .indigo: return "Indigo"
        case .slate: return "Slate"
        }
    }

    public var hexValue: UInt32 {
        switch self {
        case .accent: return 0x7B5BF5
        case .ocean: return 0x2563EB
        case .emerald: return 0x059669
        case .amber: return 0xD97706
        case .rose: return 0xE11D48
        case .cyan: return 0x0891B2
        case .indigo: return 0x4F46E5
        case .slate: return 0x64748B
        }
    }
}

public enum ProfileLockTimeout: String, CaseIterable, Codable, Sendable, Identifiable {
    case never
    case minutes5
    case minutes15
    case minutes30
    case hour1

    public var id: String { rawValue }

    public var seconds: TimeInterval? {
        switch self {
        case .never: return nil
        case .minutes5: return 5 * 60
        case .minutes15: return 15 * 60
        case .minutes30: return 30 * 60
        case .hour1: return 60 * 60
        }
    }

    public var label: String {
        switch self {
        case .never: return "Never"
        case .minutes5: return "5 min"
        case .minutes15: return "15 min"
        case .minutes30: return "30 min"
        case .hour1: return "1 hour"
        }
    }
}

public struct PinCode: Equatable, Sendable, CustomDebugStringConvertible {
    public let bytes: [UInt8]

    public var debugDescription: String { "PinCode(****)" }

    public init(_ raw: String) throws {
        let utf8 = Array(raw.utf8)
        guard utf8.count == 4, utf8.allSatisfy({ $0 >= 0x30 && $0 <= 0x39 }) else {
            throw ProfileError.invalidPinCode
        }
        self.bytes = utf8
    }

    public static func parse(_ raw: String) throws -> PinCode {
        try PinCode(raw)
    }
}

public struct PinHash: Hashable, Codable, Sendable {
    public static let scheme = "pbkdf2_sha256"
    public static let defaultIterations: UInt32 = 10_000
    public static let maxIterations: UInt32 = 200_000
    public static let saltLength = 16
    public static let derivedLength = 32

    public let rawValue: String

    public init(rawValue: String) {
        self.rawValue = rawValue
    }

    public static func hash(_ pin: PinCode) throws -> PinHash {
        var salt = [UInt8](repeating: 0, count: saltLength)
        let status = SecRandomCopyBytes(kSecRandomDefault, salt.count, &salt)
        guard status == errSecSuccess else {
            throw ProfileError.randomGenerationFailed
        }
        let derived = try ProfileCrypto.pbkdf2HMACSHA256(
            password: pin.bytes,
            salt: salt,
            iterations: defaultIterations,
            derivedLength: derivedLength
        )
        let encoded = "\(scheme)$\(defaultIterations)$\(ProfileCrypto.bytesToHex(salt))$\(ProfileCrypto.bytesToHex(derived))"
        return PinHash(rawValue: encoded)
    }

    public func validateFormat() throws {
        _ = try parseParts()
    }

    public func verify(_ pin: PinCode) -> Bool {
        guard let (iterations, salt, expected) = try? parseParts() else {
            return false
        }
        guard let actual = try? ProfileCrypto.pbkdf2HMACSHA256(
            password: pin.bytes,
            salt: salt,
            iterations: iterations,
            derivedLength: Self.derivedLength
        ) else {
            return false
        }
        return ProfileCrypto.constantTimeEquals(actual, expected)
    }

    private func parseParts() throws -> (iterations: UInt32, salt: [UInt8], derived: [UInt8]) {
        let parts = rawValue.split(separator: "$", omittingEmptySubsequences: false)
        guard parts.count == 4 else {
            throw ProfileError.invalidPinHash("Invalid PIN hash format.")
        }
        let schemePart = parts[0]
        let iterPart = parts[1]
        let saltHex = parts[2]
        let hashHex = parts[3]

        guard schemePart == Self.scheme else {
            throw ProfileError.invalidPinHash("Invalid PIN hash scheme.")
        }
        guard !iterPart.isEmpty,
              iterPart.utf8.allSatisfy({ $0 >= 0x30 && $0 <= 0x39 }),
              let iterations = UInt32(iterPart)
        else {
            throw ProfileError.invalidPinHash("Invalid PIN hash iteration count.")
        }
        guard iterations >= 1 && iterations <= Self.maxIterations else {
            throw ProfileError.invalidPinHash("PIN hash iteration count is out of range.")
        }
        guard let salt = ProfileCrypto.decodeHex(saltHex, expectedByteCount: Self.saltLength) else {
            throw ProfileError.invalidPinHash("Invalid PIN hash salt.")
        }
        guard let derived = ProfileCrypto.decodeHex(hashHex, expectedByteCount: Self.derivedLength) else {
            throw ProfileError.invalidPinHash("Invalid PIN hash digest.")
        }
        return (iterations, salt, derived)
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        self.rawValue = try container.decode(String.self)
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.singleValueContainer()
        try container.encode(rawValue)
    }
}

public struct ProfileMeta: Codable, Sendable, Identifiable, Equatable, Hashable {
    public static let maxNameLength = 32

    public var id: ProfileId
    public var name: String
    public var avatarColor: ProfileAvatarColor
    public var isAdmin: Bool
    public var pinHash: PinHash?
    public var lockTimeout: ProfileLockTimeout

    public var hasPin: Bool {
        pinHash != nil
    }

    public var initials: String {
        let words = name
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .split(whereSeparator: { $0.isWhitespace })
        if words.count >= 2 {
            let first = words[0].first.map(String.init) ?? ""
            let second = words[1].first.map(String.init) ?? ""
            let combined = (first + second).uppercased()
            return combined.isEmpty ? "P" : combined
        }
        if let single = words.first {
            let prefix = String(single.prefix(2)).uppercased()
            return prefix.isEmpty ? "P" : prefix
        }
        return "P"
    }

    public init(
        id: ProfileId,
        name: String,
        avatarColor: ProfileAvatarColor = .accent,
        isAdmin: Bool = false,
        pinHash: PinHash? = nil,
        lockTimeout: ProfileLockTimeout = .never
    ) {
        self.id = id
        self.name = name
        self.avatarColor = avatarColor
        self.isAdmin = isAdmin
        self.pinHash = pinHash
        self.lockTimeout = lockTimeout
    }

    public static func mainDefault() -> ProfileMeta {
        ProfileMeta(
            id: .main,
            name: "Main Profile",
            avatarColor: .accent,
            isAdmin: true,
            pinHash: nil,
            lockTimeout: .never
        )
    }

    public static func validateName(_ raw: String) throws -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty {
            throw ProfileError.invalidProfileName("Profile name cannot be empty.")
        }
        if trimmed.count > maxNameLength {
            throw ProfileError.invalidProfileName(
                "Profile name must be \(maxNameLength) characters or fewer."
            )
        }
        let hasControl = trimmed.unicodeScalars.contains { scalar in
            CharacterSet.controlCharacters.contains(scalar)
        }
        if hasControl {
            throw ProfileError.invalidProfileName("Profile name cannot contain control characters.")
        }
        return trimmed
    }

    private enum CodingKeys: String, CodingKey {
        case id, name, avatarColor, isAdmin, pinHash, lockTimeout
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.id = try c.decode(ProfileId.self, forKey: .id)
        self.name = try c.decode(String.self, forKey: .name)
        self.avatarColor = try c.decodeIfPresent(ProfileAvatarColor.self, forKey: .avatarColor) ?? .accent
        self.isAdmin = try c.decodeIfPresent(Bool.self, forKey: .isAdmin) ?? false
        self.pinHash = try c.decodeIfPresent(PinHash.self, forKey: .pinHash)
        self.lockTimeout = try c.decodeIfPresent(ProfileLockTimeout.self, forKey: .lockTimeout) ?? .never
    }
}

public enum ProfileLockReason: String, Sendable, Equatable {
    case appLaunch
    case inactivityTimeout
    case manualLock
}

public enum ProfileLockState: Sendable, Equatable {
    case unlocked(lastActivity: Date)
    case locked(profileId: ProfileId, reason: ProfileLockReason)

    public static func initial(for active: ProfileMeta, now: Date = Date()) -> ProfileLockState {
        if active.hasPin {
            return .locked(profileId: active.id, reason: .appLaunch)
        }
        return .unlocked(lastActivity: now)
    }

    public var isLocked: Bool {
        if case .locked = self { return true }
        return false
    }

    public var lockedReason: ProfileLockReason? {
        if case .locked(_, let reason) = self { return reason }
        return nil
    }

    public var lockedProfileId: ProfileId? {
        if case .locked(let profileId, _) = self { return profileId }
        return nil
    }

    public func recordingActivity(now: Date = Date()) -> ProfileLockState {
        switch self {
        case .unlocked:
            return .unlocked(lastActivity: now)
        case .locked:
            return self
        }
    }

    public func checkInactivity(
        active: ProfileMeta,
        activelyPlaying: Bool,
        now: Date = Date()
    ) -> ProfileLockState {
        guard case .unlocked(let lastActivity) = self else {
            return self
        }
        guard active.hasPin else {
            return self
        }
        if activelyPlaying {
            return .unlocked(lastActivity: now)
        }
        guard let timeout = active.lockTimeout.seconds else {
            return self
        }
        let elapsed = max(0, now.timeIntervalSince(lastActivity))
        if elapsed >= timeout {
            return .locked(profileId: active.id, reason: .inactivityTimeout)
        }
        return self
    }
}

public struct ProfileCounts: Sendable, Equatable {
    public let libraryCount: Int
    public let historyCount: Int
    public let addonCount: Int

    public init(libraryCount: Int, historyCount: Int, addonCount: Int) {
        self.libraryCount = libraryCount
        self.historyCount = historyCount
        self.addonCount = addonCount
    }
}

public enum AddonCloneMode: String, CaseIterable, Sendable, Identifiable {
    case merge
    case replace

    public var id: String { rawValue }

    public var label: String {
        switch self {
        case .merge: return "Merge"
        case .replace: return "Replace"
        }
    }
}

public struct ExportSyncSummary: Codable, Sendable, Equatable {
    public let serverURL: String
    public let accountId: String
    public let email: String
    public let cursor: Int64
    public let lastSyncedAtMs: Int64

    public init(
        serverURL: String,
        accountId: String,
        email: String,
        cursor: Int64,
        lastSyncedAtMs: Int64
    ) {
        self.serverURL = serverURL
        self.accountId = accountId
        self.email = email
        self.cursor = cursor
        self.lastSyncedAtMs = lastSyncedAtMs
    }
}

public struct ExportProfileSummary: Codable, Sendable, Equatable {
    public let id: ProfileId
    public let name: String
    public let avatarColor: ProfileAvatarColor
    public let isAdmin: Bool
    public let pinLocked: Bool
    public let lockTimeout: ProfileLockTimeout
    public let syncAccount: ExportSyncSummary?
    public let stremioLinked: Bool
    public let addons: [Addon]
    public let library: [MediaMeta]
    public let history: [WatchHistoryEntry]
    public let searchHistory: [String]

    public init(
        id: ProfileId,
        name: String,
        avatarColor: ProfileAvatarColor,
        isAdmin: Bool,
        pinLocked: Bool,
        lockTimeout: ProfileLockTimeout,
        syncAccount: ExportSyncSummary?,
        stremioLinked: Bool,
        addons: [Addon],
        library: [MediaMeta],
        history: [WatchHistoryEntry],
        searchHistory: [String]
    ) {
        self.id = id
        self.name = name
        self.avatarColor = avatarColor
        self.isAdmin = isAdmin
        self.pinLocked = pinLocked
        self.lockTimeout = lockTimeout
        self.syncAccount = syncAccount
        self.stremioLinked = stremioLinked
        self.addons = addons
        self.library = library
        self.history = history
        self.searchHistory = searchHistory
    }
}

public struct AccountExport: Codable, Sendable, Equatable {
    public static let currentSchemaVersion = 1

    public let schemaVersion: Int
    public let exportedAtMs: Int64
    public let profiles: [ExportProfileSummary]
    public let activeProfileId: String
    public let sync: ExportSyncSummary?
    public let cloudExportJSON: String?

    public init(
        schemaVersion: Int = AccountExport.currentSchemaVersion,
        exportedAtMs: Int64,
        profiles: [ExportProfileSummary],
        activeProfileId: String,
        sync: ExportSyncSummary? = nil,
        cloudExportJSON: String? = nil
    ) {
        self.schemaVersion = schemaVersion
        self.exportedAtMs = exportedAtMs
        self.profiles = profiles
        self.activeProfileId = activeProfileId
        self.sync = sync
        self.cloudExportJSON = cloudExportJSON
    }
}

private enum ProfileCrypto {
    private static let hexDigits: [UInt8] = Array("0123456789abcdef".utf8)

    static func bytesToHex(_ bytes: [UInt8]) -> String {
        var out = [UInt8]()
        out.reserveCapacity(bytes.count * 2)
        for byte in bytes {
            out.append(hexDigits[Int(byte >> 4)])
            out.append(hexDigits[Int(byte & 0x0F)])
        }
        return String(decoding: out, as: UTF8.self)
    }

    static func decodeHex(_ hex: Substring, expectedByteCount: Int) -> [UInt8]? {
        let utf8 = Array(hex.utf8)
        guard utf8.count == expectedByteCount * 2 else {
            return nil
        }
        var out = [UInt8](repeating: 0, count: expectedByteCount)
        for index in 0..<expectedByteCount {
            guard let hi = hexNibble(utf8[index * 2]),
                  let lo = hexNibble(utf8[index * 2 + 1])
            else {
                return nil
            }
            out[index] = (hi << 4) | lo
        }
        return out
    }

    private static func hexNibble(_ byte: UInt8) -> UInt8? {
        switch byte {
        case 0x30...0x39:
            return byte - 0x30
        case 0x61...0x66:
            return byte - 0x61 + 10
        case 0x41...0x46:
            return byte - 0x41 + 10
        default:
            return nil
        }
    }

    static func pbkdf2HMACSHA256(
        password: [UInt8],
        salt: [UInt8],
        iterations: UInt32,
        derivedLength: Int
    ) throws -> [UInt8] {
        var derived = [UInt8](repeating: 0, count: derivedLength)
        let status: Int32 = password.withUnsafeBytes { passwordRaw in
            let passwordPtr = passwordRaw.bindMemory(to: Int8.self).baseAddress
            return salt.withUnsafeBufferPointer { saltBuffer in
                derived.withUnsafeMutableBufferPointer { derivedBuffer in
                    CCKeyDerivationPBKDF(
                        CCPBKDFAlgorithm(kCCPBKDF2),
                        passwordPtr,
                        password.count,
                        saltBuffer.baseAddress,
                        salt.count,
                        CCPseudoRandomAlgorithm(kCCPRFHmacAlgSHA256),
                        iterations,
                        derivedBuffer.baseAddress,
                        derivedLength
                    )
                }
            }
        }
        guard status == kCCSuccess else {
            throw ProfileError.keyDerivationFailed
        }
        return derived
    }

    @inline(never)
    static func constantTimeEquals(_ lhs: [UInt8], _ rhs: [UInt8]) -> Bool {
        guard lhs.count == rhs.count else {
            return false
        }
        var diff: UInt8 = 0
        for index in lhs.indices {
            diff |= lhs[index] ^ rhs[index]
        }
        return diff == 0
    }
}
