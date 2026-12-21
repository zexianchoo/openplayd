use std::io::{self, Write};

pub(crate) enum Response<'a> {
    Ok(&'a str),
    NotImplemented(&'a str),
    BadRequest,
}

impl Response<'_> {
    pub(crate) fn write_to(&self, mut output: impl Write) -> io::Result<()> {
        let (status, seq) = match self {
            Self::Ok(seq) => ("200 OK", seq),
            Self::NotImplemented(seq) => ("501 Not Implemented", seq),
            Self::BadRequest => {
                return output.write_all(b"RTSP/1.0 400 Bad Request\r\nContent-Length: 0\r\n\r\n");
            }
        };
        write!(
            output,
            "RTSP/1.0 {status}\r\nCSeq: {seq}\r\nPublic: OPTIONS\r\nContent-Length: 0\r\n\r\n"
        )
    }
}
