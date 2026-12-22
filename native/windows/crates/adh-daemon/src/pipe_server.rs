use std::io;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;

use adh_protocol::{ErrorInfo, RequestEnvelope, ResponseEnvelope};
use adh_windows_bindings::{NamedPipeClient, NamedPipeServer};

use crate::request_router::{route, DaemonState};

const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;

pub fn serve(state: Arc<DaemonState>) -> io::Result<()> {
    let mut clients = Vec::new();
    while !state.shutdown.load(Ordering::Acquire) {
        let server = NamedPipeServer::create(&state.pipe_name, &state.session.user_sid)?;
        let connection = server.accept()?;
        if state.shutdown.load(Ordering::Acquire) {
            break;
        }
        let client_state = Arc::clone(&state);
        clients.push(thread::spawn(move || {
            let _ = handle_connection(&client_state, connection);
        }));
    }
    for client in clients {
        let _ = client.join();
    }
    Ok(())
}

fn handle_connection(
    state: &Arc<DaemonState>,
    connection: adh_windows_bindings::NamedPipeConnection,
) -> io::Result<()> {
    let caller = connection.client_identity()?;
    if caller.user_sid != state.session.user_sid
        || caller.terminal_session_id != state.session.terminal_session_id
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "named-pipe caller does not match daemon user and terminal session",
        ));
    }
    let payload = connection.read_frame(MAX_FRAME_BYTES)?;
    let request: RequestEnvelope = match serde_json::from_slice(&payload) {
        Ok(request) => request,
        Err(error) => {
            let response = malformed_response(state, error);
            connection
                .write_frame(&serde_json::to_vec(&response).map_err(std::io::Error::other)?)?;
            return Ok(());
        }
    };
    let outcome = route(state, request);
    let payload = serde_json::to_vec(&outcome.response).map_err(std::io::Error::other)?;
    let written = connection.write_frame(&payload);
    // Even if the maintenance client disconnected, wake the blocking accept.
    if outcome.shutdown {
        let _ = NamedPipeClient::connect(&state.pipe_name, 250);
    }
    written
}

fn malformed_response(state: &DaemonState, error: serde_json::Error) -> ResponseEnvelope {
    ResponseEnvelope {
        id: "malformed".into(),
        adh_version: state.identity.adh_version.clone(),
        runtime_id: state.identity.runtime_id.clone(),
        ok: false,
        result: None,
        error: Some(ErrorInfo {
            code: "invalid_argument".into(),
            message: error.to_string(),
            recovery: None,
            retryable: false,
            details: Default::default(),
        }),
    }
}
