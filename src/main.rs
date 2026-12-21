use std::{io, net::TcpListener, sync::Arc, thread};

fn main() -> io::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:7000")?;
    eprintln!("openplayer: RTSP on {}", listener.local_addr()?);
    let slots = Arc::new(());
    for incoming in listener.incoming() {
        let stream = incoming?;
        // Only this accept loop creates permits. Workers only drop them.
        if Arc::strong_count(&slots) > 32 {
            continue;
        }
        let permit = Arc::clone(&slots);
        thread::Builder::new().spawn(move || {
            let _permit = permit;
            if let Err(error) = openplayer::serve(stream) {
                eprintln!("RTSP connection: {error}");
            }
        })?;
    }
    Ok(())
}
