// Tests for the corresponding production module.
use super::client_disconnected;
use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

#[test]
fn recognizes_expected_client_disconnects() {
    for kind in [
        std::io::ErrorKind::BrokenPipe,
        std::io::ErrorKind::ConnectionReset,
        std::io::ErrorKind::ConnectionAborted,
    ] {
        assert!(client_disconnected(&std::io::Error::from(kind)));
    }
    assert!(!client_disconnected(&std::io::Error::from(
        std::io::ErrorKind::WriteZero,
    )));
}

fn tcp_pair() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind a local port");
    let address = listener.local_addr().expect("local address");
    let client = TcpStream::connect(address).expect("connect to the listener");
    let (server, _) = listener.accept().expect("accept the connection");
    (client, server)
}

fn write_head(client: &mut TcpStream, content_length: usize) {
    client
        .write_all(
            format!(
                "POST /api/config/editable HTTP/1.1\r\nHost: localhost\r\nContent-Length: {content_length}\r\n\r\n"
            )
            .as_bytes(),
        )
        .expect("write the request head");
}

#[test]
fn oversized_content_length_is_rejected_before_reading_the_body() {
    let (mut client, mut server) = tcp_pair();
    server
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("set a read timeout");
    // 64 MiB declared, no body sent: the server must refuse from the header,
    // not allocate the buffer and wait.
    write_head(&mut client, 64 * 1024 * 1024);

    let started = Instant::now();
    let result = super::read_request(&mut server);
    let elapsed = started.elapsed();

    match result {
        Err(super::RequestReadError::BodyTooLarge { declared, limit }) => {
            assert_eq!(declared, 64 * 1024 * 1024);
            assert_eq!(limit, super::MAX_REQUEST_BODY_BYTES);
        }
        _ => panic!("an oversized declared body must be refused from the header"),
    }
    assert!(
        elapsed < Duration::from_secs(1),
        "the request must be refused without waiting for the body, took {elapsed:?}"
    );
}

#[test]
fn oversized_body_is_answered_with_413() {
    let (mut client, mut server) = tcp_pair();
    write_head(&mut client, 64 * 1024 * 1024);

    let error = match super::read_request(&mut server) {
        Err(error) => error,
        Ok(_) => panic!("an oversized declared body must be refused"),
    };
    let response = error
        .response()
        .expect("a body-too-large refusal must carry a response");
    super::write_response(&mut server, &response).expect("write the refusal");
    server
        .shutdown(std::net::Shutdown::Write)
        .expect("finish the response");

    client
        .set_read_timeout(Some(Duration::from_secs(2)))
        .expect("set a read timeout");
    let mut reply = String::new();
    client.read_to_string(&mut reply).expect("read the reply");
    assert!(
        reply.starts_with("HTTP/1.1 413 Payload Too Large\r\n"),
        "the client must see a 413 status, got: {reply:?}"
    );
    assert!(
        reply.contains(&format!(
            "exceeds the {} byte limit",
            super::MAX_REQUEST_BODY_BYTES
        )),
        "the refusal should explain the limit, got: {reply:?}"
    );
}

#[test]
fn body_at_the_limit_is_still_accepted() {
    let (mut client, mut server) = tcp_pair();
    write_head(&mut client, super::MAX_REQUEST_BODY_BYTES);
    let body = vec![b'x'; super::MAX_REQUEST_BODY_BYTES];
    let writer = std::thread::spawn(move || {
        client.write_all(body.as_slice())?;
        client.shutdown(std::net::Shutdown::Write)
    });

    let request = match super::read_request(&mut server) {
        Ok(request) => request,
        Err(_) => panic!("a body at the limit must be accepted"),
    };
    writer
        .join()
        .expect("the body writer must not panic")
        .expect("write the body");
    assert_eq!(request.body.len(), super::MAX_REQUEST_BODY_BYTES);
}
