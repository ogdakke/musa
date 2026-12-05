// C ABI over MusicKit, which is Swift-only. Every asynchronous call takes a context pointer and a
// callback, and calls the callback exactly once, on an arbitrary thread. The string passed to the
// callback is only valid for the duration of the call.

import Foundation
import MusicKit

/// `status` is 0 on success (payload is the result) and 1 on failure (payload is the error text).
public typealias CkCallback = @convention(c) (UnsafeMutableRawPointer?, Int32, UnsafePointer<CChar>?) -> Void

private struct Reply: @unchecked Sendable {
    let ctx: UnsafeMutableRawPointer?
    let cb: CkCallback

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
@_cdecl("ck_auth_status")
public func ckAuthStatus() -> Int32 {
    code(MusicAuthorization.currentStatus)
}

/// Shows the system consent dialog if the user has not decided yet. Payload: the status code.
@_cdecl("ck_request_authorization")
public func ckRequestAuthorization(_ ctx: UnsafeMutableRawPointer?, _ cb: CkCallback) {
    let reply = Reply(ctx: ctx, cb: cb)
    Task { reply.ok(String(code(await MusicAuthorization.request()))) }
}

/// Developer token minted by the system for this app's bundle ID. Needs no user consent.
@_cdecl("ck_developer_token")
public func ckDeveloperToken(_ ignoreCache: Bool, _ ctx: UnsafeMutableRawPointer?, _ cb: CkCallback) {
    let reply = Reply(ctx: ctx, cb: cb)
    Task {
        do {
            let options: MusicTokenRequestOptions = ignoreCache ? .ignoreCache : []
            reply.ok(try await MusicDataRequest.tokenProvider.developerToken(options: options))
        } catch { reply.fail(error) }
    }
}

/// Music User Token for the signed-in Apple Account. Requires authorization.
@_cdecl("ck_user_token")
public func ckUserToken(
    _ developerToken: UnsafePointer<CChar>, _ ignoreCache: Bool, _ ctx: UnsafeMutableRawPointer?, _ cb: CkCallback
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
@_cdecl("ck_can_play_catalog")
public func ckCanPlayCatalog(_ ctx: UnsafeMutableRawPointer?, _ cb: CkCallback) {
    let reply = Reply(ctx: ctx, cb: cb)
    Task {
        do { reply.ok(try await MusicSubscription.current.canPlayCatalogContent ? "1" : "0") } catch { reply.fail(error) }
    }
}
