mod frame;
mod request;
mod response;

pub(crate) use frame::Frame;
pub(crate) use request::{Method, Request, Target};
pub(crate) use response::Response;

/// Only RTSP/1.0 reaches method dispatch. No HTTP fallback or body handler.
pub(crate) fn dispatch(frame: &[u8]) -> Response<'_> {
    let Ok(request) = Request::parse(frame) else {
        return Response::BadRequest;
    };
    match (request.method, request.target) {
        (Method::Options, Target::Asterisk | Target::Resource(_)) => Response::Ok(request.seq),
        (Method::Other(_), _) => Response::NotImplemented(request.seq),
    }
}
