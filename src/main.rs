#[allow(unused_imports)]
use std::net::TcpListener;
use std::{ io::{Read, Write}, net::TcpStream};
use std::thread;
use std::sync::Arc;
use std::path::{Path,PathBuf};
use flate2::write::GzEncoder;
use flate2::Compression;

fn main() {
    // You can use print statements as follows for debugging, they'll be visible when running tests.
    println!("Logs from your program will appear here!");

    // Collect command line arguments
    let args: Vec<String> =  std::env::args().collect();

    // Extract the directory from the arguments
    let directory = match args.get(2) {
        Some(dir) => dir.clone(),
        None => { println!("Missing argument");
        return;
        }
    };
    // Give each thread shared ownership of the directory
    let directory = Arc::new(PathBuf::from(directory));

    let listener = TcpListener::bind("127.0.0.1:4221").unwrap();
    
     for stream in listener.incoming() {
         match stream {
             Ok(stream) => {
                 println!("accepted new connection");
                 let directory = Arc::clone(&directory);
                 // as_path() converts the PathBuf reference to Path reference
                 thread::spawn(move || {
                    handle_write(stream, directory.as_path());
                });

             }
             Err(e) => {
                 println!("error: {}", e);
             }
         }
     }
}


fn handle_write(mut stream: TcpStream, dir: &Path) {
    // Storing the incoming stream in a buffer
    let mut buf = [0u8;32];
    
    loop {
        
        // Request is an accumulation buffer.
        // Contains everything that we will receive
        let mut request = Vec::new();

        loop {
        // read() puts the received bytes into the buffer 
        // and returns the number of bytes
            let bytes_read = stream.read(&mut buf).unwrap();

            if bytes_read == 0{
                return;
            }
            
            // Here we use extend_from_slice since the vector may nto be fixed
            // and request fills the buffer with bytes
            request.extend_from_slice(&buf[..bytes_read]);
            // Here the request stops at the byte where the header ends
            if request.windows(4)
                .any(|window|window == b"\r\n\r\n") {
                break;
            }
            println!("Header_loop {}", bytes_read);
        }
        // use the request position to find where the bytes end 
        let header_end = request.windows(4)
                        .position(|window|window == b"\r\n\r\n")
                        .unwrap();

        // Extract the header portion into string 
        let headers = std::str::from_utf8(&request[..header_end]).unwrap();

        // Starting position of the body byte
        let body_start = header_end + 4;
        
        // Here we use to_vec() since we are initializing from an existing slice
        // Selects all bytes after the header separator till the end of the
        // accumulated request
        let mut body = request[body_start..].to_vec();

        // Headers is being split. No use for request here
        let mut part = headers.split_whitespace();

        let _method = part.next().unwrap();
        let path = part.next().unwrap();

        let mut user_agent = "";
        let mut content_length:usize = 0;
        let mut supports_gzip = false;
        let mut close_connection = false;


        // Extract the echo path using strip_prefix(). 
        let echo_string = path.strip_prefix("/echo/");

        // Extract the file from the path
        let file_path = path.strip_prefix("/files/");


        for line in headers.lines() {
            match line.split_once(":") {
                Some((key,value)) => {
                    if key.trim().eq_ignore_ascii_case("user-agent") {
                        user_agent = value.trim();
                    }
                    if key.trim().eq_ignore_ascii_case("content-length") {
                        // .parse() is for converting &str to any other type
                        content_length = value.trim().parse().unwrap();
                    }
                    if key.trim().eq_ignore_ascii_case("accept-encoding") {
                        for encoding in value.split(",") {
                            if encoding.trim().eq_ignore_ascii_case("gzip") {
                                supports_gzip = true;
                            }
                        }
                    }
                    if key.trim().eq_ignore_ascii_case("connection") {
                        if value.trim().eq_ignore_ascii_case("close") {
                            close_connection = true;
                        }
                    }
                }
                None => {}
            }
        } 

        while body.len() < content_length {
            let remaining = content_length - body.len();
            let read_size = remaining.min(buf.len());

            
            let bytes_read = stream.read(&mut buf[..read_size]).unwrap();
            if bytes_read == 0{
                break;
            }
            body.extend_from_slice(&buf[..bytes_read]);
            println!("body_loop {}", bytes_read);
        }
        println!("content_length {}", content_length);
        println!("body length {}", body.len());
        println!("body {:?}", std::str::from_utf8(&body));


        let (status, content_type, body) = if path == "/" {
            (
                "200 OK",
                "",
                Vec::new()
            )
            
        } else if let Some(body) = echo_string {
            (
                "200 OK",
                "text/plain",
                body.as_bytes().to_vec()
            )
        } else if path == "/user-agent" {
            (
                "200 OK",
                "text/plain",
                user_agent.as_bytes().to_vec()
            )
        } else if let Some(filename) = file_path {

            let full_path = dir.join(filename);

            let contents = std::fs::read(&full_path);

            match contents {
                Ok(body) => {
                (
                    "200 OK",
                    "application/octet-stream",
                    body
                )
            }
            Err(e) => {
                    println!("Could not read the file: {}", e);
                    (
                        "404 Not found",
                        "",
                        Vec::new()
                    )
                }
            }
        } else {
            (
                "404 Not found",
                "",
                Vec::new()

            )
        };
        // Compression
        let body = if supports_gzip {
            let mut encoder = GzEncoder::new(
                Vec::new(),
                Compression::default()
            );
            encoder.write_all(&body).unwrap();
            encoder.finish().unwrap()
        } else {
            body
        };
        let mut response = format!(
            "HTTP/1.1 {}\r\n",
            status
        );

        if !content_type.is_empty() {
            response.push_str(&format!("Content-Type: {}\r\n",content_type));
        }

        response.push_str(&format!("Content-Length: {}\r\n", body.len()));

        if supports_gzip {
            response.push_str("Content-Encoding: gzip\r\n");
        }

        if close_connection{
            response.push_str("Connection: close\r\n");
        }

        response.push_str("\r\n");

        let mut response = response.into_bytes();
        response.extend_from_slice(&body);

        stream.write_all(&response).unwrap();
        
        if close_connection {
            return;
        }
    }
}
