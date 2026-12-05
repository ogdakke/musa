// C ABI over MusicKit, which is Swift-only. Every asynchronous call takes a context pointer and a
// callback, and calls the callback exactly once, on an arbitrary thread. The string passed to the
// callback is only valid for the duration of the call.

import Combine
import Foundation
import MusicKit

/// `status` is 0 on success (payload is the result) and 1 on failure (payload is the error text).
public typealias MusaCallback = @convention(c) (UnsafeMutableRawPointer?, Int32, UnsafePointer<CChar>?) -> Void

private struct Reply: @unchecked Sendable {
    let ctx: UnsafeMutableRawPointer?
    let cb: MusaCallback

    func ok(_ payload: String) { payload.withCString { cb(ctx, 0, $0) } }
    func fail(_ error: Error) { String(describing: error).withCString { cb(ctx, 1, $0) } }
}

private func code(_ status: MusicAuthorization.Status) -> Int32 {
    switch status {
    case .notDetermined: return 0
    case .denied: return 1
    case .restricted: return 2
    case .authorized: return 3
    @unknown default: return -1
    }
}

/// Current Apple Music authorization for this app. Never prompts.
@_cdecl("musa_auth_status")
public func musaAuthStatus() -> Int32 {
    code(MusicAuthorization.currentStatus)
}

/// Shows the system consent dialog if the user has not decided yet. Payload: the status code.
@_cdecl("musa_request_authorization")
public func musaRequestAuthorization(_ ctx: UnsafeMutableRawPointer?, _ cb: MusaCallback) {
    let reply = Reply(ctx: ctx, cb: cb)
    Task { reply.ok(String(code(await MusicAuthorization.request()))) }
}

/// Developer token minted by the system for this app's bundle ID. Needs no user consent.
@_cdecl("musa_developer_token")
public func musaDeveloperToken(_ ignoreCache: Bool, _ ctx: UnsafeMutableRawPointer?, _ cb: MusaCallback) {
    let reply = Reply(ctx: ctx, cb: cb)
    Task {
        do {
            let options: MusicTokenRequestOptions = ignoreCache ? .ignoreCache : []
            reply.ok(try await MusicDataRequest.tokenProvider.developerToken(options: options))
        } catch { reply.fail(error) }
    }
}

/// Music User Token for the signed-in Apple Account. Requires authorization.
@_cdecl("musa_user_token")
public func musaUserToken(
    _ developerToken: UnsafePointer<CChar>, _ ignoreCache: Bool, _ ctx: UnsafeMutableRawPointer?, _ cb: MusaCallback
) {
    let reply = Reply(ctx: ctx, cb: cb)
    let developerToken = String(cString: developerToken)
    Task {
        do {
            let options: MusicTokenRequestOptions = ignoreCache ? .ignoreCache : []
            reply.ok(try await MusicDataRequest.tokenProvider.userToken(for: developerToken, options: options))
        } catch { reply.fail(error) }
    }
}

/// Payload: "1" if the account can play catalog content (an active subscription), else "0".
@_cdecl("musa_can_play_catalog")
public func musaCanPlayCatalog(_ ctx: UnsafeMutableRawPointer?, _ cb: MusaCallback) {
    let reply = Reply(ctx: ctx, cb: cb)
    Task {
        do { reply.ok(try await MusicSubscription.current.canPlayCatalogContent ? "1" : "0") } catch { reply.fail(error) }
    }
}

// ---------------------------------------------------------------- playback

/// One song to play, as Musa describes it. `tag` is Musa's name for this place in its queue and
/// comes back in every event.
private struct Item: Decodable {
    let tag: UInt64
    let id: String
    let catalogId: String
    let name: String
    let artist: String
    let album: String
    let durationMs: Int
}

private struct Request: Decodable {
    /// Musa numbers each fresh start, so it can drop events from the one before.
    let generation: UInt64
    let items: [Item]
    let at: Double
    let play: Bool
}

/// Builds a MusicKit song from what the library cache already holds, so starting playback
/// needs no request first. MusicKit decodes its items from the Apple Music API's JSON.
private func song(_ item: Item) throws -> Song {
    // Library ids start with "i.". A song that sits in a playlist without being in the
    // library has an id like "a.123", which nothing plays: its catalogue id does. Anything
    // else is a catalogue id already.
    let inLibrary = item.id.hasPrefix("i.")
    let id = inLibrary || item.catalogId.isEmpty ? item.id : item.catalogId
    var params: [String: Any] = ["id": id, "kind": "song"]
    if inLibrary { params["isLibrary"] = true }
    if inLibrary && !item.catalogId.isEmpty { params["catalogId"] = item.catalogId }
    let json: [String: Any] = [
        "id": id,
        "type": inLibrary ? "library-songs" : "songs",
        "attributes": [
            "name": item.name,
            "artistName": item.artist,
            "albumName": item.album,
            "durationInMillis": item.durationMs,
            "playParams": params,
        ],
    ]
    return try JSONDecoder().decode(Song.self, from: JSONSerialization.data(withJSONObject: json))
}

@MainActor
private final class Player {
    static let shared = Player()

    private let player = ApplicationMusicPlayer.shared
    private var reply: Reply?
    private var tags: [String: UInt64] = [:]
    private var generation: UInt64 = 0
    private var failure: String?
    private var watching = Set<AnyCancellable>()
    private var clock: Timer?

    func start(_ reply: Reply) {
        self.reply = reply
        watch()
        // Once a second while playing, so Musa's clock can't drift.
        clock = Timer.scheduledTimer(withTimeInterval: 1.0, repeats: true) { _ in
            Task { @MainActor in
                if Player.shared.player.state.playbackStatus == .playing { Player.shared.report() }
            }
        }
    }

    /// The queue object is replaced on every fresh start, so this runs again each time.
    private func watch() {
        watching.removeAll()
        let later: () -> Void = { DispatchQueue.main.async { Task { @MainActor in Player.shared.report() } } }
        player.state.objectWillChange.sink { _ in later() }.store(in: &watching)
        player.queue.objectWillChange.sink { _ in later() }.store(in: &watching)
    }

    private func entry(_ item: Item) throws -> MusicPlayer.Queue.Entry {
        let entry = MusicPlayer.Queue.Entry(try song(item))
        tags[entry.id] = item.tag
        return entry
    }

    func play(_ request: Request) async {
        generation = request.generation
        failure = nil
        tags.removeAll()
        do {
            let entries = try request.items.map(entry)
            guard let first = entries.first else { return }
            player.queue = ApplicationMusicPlayer.Queue(entries, startingAt: first)
            watch()
            try await begin(request)
            // A newer request took over while this one was starting.
            guard generation == request.generation else { return }
            if request.at > 0 { player.playbackTime = request.at }
        } catch {
            failure = String(describing: error)
        }
        report()
    }

    /// Starts the queue just set. MusicKit often refuses the first try after a fresh queue,
    /// most of all the first one after launch, and takes the next. So a failure is only
    /// reported once three tries have failed.
    private func begin(_ request: Request) async throws {
        var last: Error?
        for wait in [0, 300, 900] as [UInt64] {
            if wait > 0 { try? await Task.sleep(nanoseconds: wait * 1_000_000) }
            guard generation == request.generation else { return }
            do {
                if request.play {
                    try await player.play()
                } else {
                    try await player.prepareToPlay()
                }
                return
            } catch {
                last = error
                NSLog("Musa: the player refused to start, try again: %@", String(describing: error))
            }
        }
        if let last { throw last }
    }

    /// Replaces everything after the current song.
    func setNext(_ items: [Item]) {
        do {
            let entries = try items.map(entry)
            let current = player.queue.currentEntry
            if let current, let index = player.queue.entries.firstIndex(where: { $0.id == current.id }) {
                let after = player.queue.entries.index(after: index)
                player.queue.entries.removeSubrange(after...)
            }
            player.queue.entries.append(contentsOf: entries)
        } catch {
            failure = String(describing: error)
            report()
        }
    }

    func pause() { player.pause() }

    func resume() async {
        do { try await player.play() } catch { failure = String(describing: error) }
        report()
    }

    func seek(_ seconds: Double) {
        player.playbackTime = seconds
        report()
    }

    func stop() {
        player.stop()
        report()
    }

    func repeatOne(_ on: Bool) { player.state.repeatMode = on ? .one : MusicPlayer.RepeatMode.none }

    /// The id of the song playing, or "". The player makes its own queue entries, so this is
    /// what tells Musa where the player is.
    private func currentSong() -> String {
        guard let entry = player.queue.currentEntry else { return "" }
        switch entry.item {
        case .song(let song): return song.id.rawValue
        case .musicVideo(let video): return video.id.rawValue
        default: return ""
        }
    }

    func report() {
        guard let reply else { return }
        let status: String
        switch player.state.playbackStatus {
        case .playing: status = "playing"
        case .paused: status = "paused"
        case .interrupted: status = "paused"
        case .seekingForward, .seekingBackward: status = "playing"
        default: status = "stopped"
        }
        var event: [String: Any] = [
            "generation": generation,
            "status": status,
            "time": player.playbackTime,
            "tag": player.queue.currentEntry.flatMap { tags[$0.id] } ?? 0,
            "song": currentSong(),
        ]
        if let failure { event["error"] = failure }
        self.failure = nil
        if let data = try? JSONSerialization.data(withJSONObject: event), let text = String(data: data, encoding: .utf8) {
            reply.ok(text)
        }
    }
}

private func decode<T: Decodable>(_ json: UnsafePointer<CChar>, as type: T.Type) -> T? {
    try? JSONDecoder().decode(type, from: Data(String(cString: json).utf8))
}

/// Registers the one event callback. It fires on the main thread, many times, with a JSON
/// object: generation, status, time, tag and sometimes error.
@_cdecl("musa_player_start")
public func musaPlayerStart(_ ctx: UnsafeMutableRawPointer?, _ cb: MusaCallback) {
    let reply = Reply(ctx: ctx, cb: cb)
    Task { @MainActor in Player.shared.start(reply) }
}

/// Starts a fresh queue: `{"generation", "items": [..], "at": seconds, "play": bool}`.
@_cdecl("musa_player_play")
public func musaPlayerPlay(_ json: UnsafePointer<CChar>) {
    guard let request = decode(json, as: Request.self) else { return }
    Task { @MainActor in await Player.shared.play(request) }
}

/// Replaces what follows the current song with a JSON array of items.
@_cdecl("musa_player_set_next")
public func musaPlayerSetNext(_ json: UnsafePointer<CChar>) {
    guard let items = decode(json, as: [Item].self) else { return }
    Task { @MainActor in Player.shared.setNext(items) }
}

@_cdecl("musa_player_pause")
public func musaPlayerPause() { Task { @MainActor in Player.shared.pause() } }

@_cdecl("musa_player_resume")
public func musaPlayerResume() { Task { @MainActor in await Player.shared.resume() } }

@_cdecl("musa_player_seek")
public func musaPlayerSeek(_ seconds: Double) { Task { @MainActor in Player.shared.seek(seconds) } }

@_cdecl("musa_player_stop")
public func musaPlayerStop() { Task { @MainActor in Player.shared.stop() } }

@_cdecl("musa_player_repeat_one")
public func musaPlayerRepeatOne(_ on: Bool) { Task { @MainActor in Player.shared.repeatOne(on) } }
