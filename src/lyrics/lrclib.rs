//! The LRCLIB lyrics service, <https://lrclib.net/docs>.

use std::thread;
use std::time::{Duration, Instant};

use super::matching::Song;
use super::source::{Failure, Record, Source};

const USER_AGENT: &str = concat!(
    "NoStatic/",
    env!("CARGO_PKG_VERSION"),
    " (",
    env!("CARGO_PKG_REPOSITORY"),
    ")"
);
const TIMEOUT: Duration = Duration::from_secs(15);
/// The service asks for a short pause between requests.
const PAUSE: Duration = Duration::from_millis(300);

pub struct Lrclib {
    agent: ureq::Agent,
    address: String,
    last_request: Option<Instant>,
}

impl Default for Lrclib {
    fn default() -> Self {
        Self::at("https://lrclib.net", TIMEOUT)
    }
}

impl Lrclib {
    pub fn at(address: &str, timeout: Duration) -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(timeout))
            .http_status_as_error(false)
            .user_agent(USER_AGENT)
            .build();
        Self {
            agent: config.into(),
            address: address.to_string(),
            last_request: None,
        }
    }

    /// Returns `None` when the service doesn't have it.
    fn request(&mut self, path: &str, query: &[(&str, &str)]) -> Result<Option<String>, Failure> {
        if let Some(last) = self.last_request {
            thread::sleep(PAUSE.saturating_sub(last.elapsed()));
        }
        let failure = |reason: String| Failure {
            reason,
            retry_after: None,
        };
        let request = self.agent.get(format!("{}{path}", self.address));
        let answer = request.query_pairs(query.iter().copied()).call();
        self.last_request = Some(Instant::now());
        let mut answer = answer.map_err(|error| failure(error.to_string()))?;
        match answer.status().as_u16() {
            200 => {
                let body = answer.body_mut().read_to_string();
                body.map(Some).map_err(|error| failure(error.to_string()))
            }
            400 | 404 => Ok(None),
            status => {
                let wait = answer.headers().get("retry-after");
                let wait = wait.and_then(|value| value.to_str().ok()?.trim().parse().ok());
                Err(Failure {
                    reason: format!("the lyrics service answered {status}"),
                    retry_after: wait.map(Duration::from_secs),
                })
            }
        }
    }
}

fn read<T: serde::de::DeserializeOwned>(body: &str) -> Result<T, Failure> {
    serde_json::from_str(body).map_err(|error| Failure {
        reason: format!("the lyrics service sent something unexpected: {error}"),
        retry_after: None,
    })
}

impl Source for Lrclib {
    fn get(&mut self, song: &Song) -> Result<Option<Record>, Failure> {
        let duration = song.duration.map(|seconds| seconds.round().to_string());
        let mut query = vec![("track_name", &*song.title), ("artist_name", &*song.artist)];
        if !song.album.is_empty() {
            query.push(("album_name", &song.album));
        }
        if let Some(duration) = &duration {
            query.push(("duration", duration));
        }
        let body = self.request("/api/get", &query)?;
        body.map(|body| read(&body)).transpose()
    }

    fn search(&mut self, title: &str, artist: Option<&str>) -> Result<Vec<Record>, Failure> {
        let mut query = vec![("track_name", title)];
        query.extend(artist.map(|artist| ("artist_name", artist)));
        let body = self.request("/api/search", &query)?;
        body.map_or(Ok(Vec::new()), |body| read(&body))
    }

    fn any(&mut self, words: &str) -> Result<Vec<Record>, Failure> {
        let body = self.request("/api/search", &[("q", words)])?;
        body.map_or(Ok(Vec::new()), |body| read(&body))
    }
}

/// These use a fake server on this PC. The real service is never called.
#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    use super::*;

    /// Gives each answer once, and returns the requests it got.
    fn server(answers: Vec<String>) -> (String, thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let requests = thread::spawn(move || {
            let mut requests = Vec::new();
            for answer in answers {
                let (mut stream, _) = listener.accept().unwrap();
                let lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let lines = lines.map(|line| line.unwrap());
                let head: Vec<String> = lines.take_while(|line| !line.is_empty()).collect();
                requests.push(head.join("\n"));
                stream.write_all(answer.as_bytes()).unwrap();
            }
            requests
        });
        (address, requests)
    }

    fn answer(status: &str, headers: &str, body: &str) -> String {
        let length = body.len();
        format!(
            "HTTP/1.1 {status}\r\n{headers}Content-Length: {length}\r\nConnection: close\r\n\r\n{body}"
        )
    }

    fn song() -> Song {
        Song {
            title: "Paper Boats & Rain".into(),
            artist: "മഴ".into(),
            album: String::new(),
            duration: Some(180.4),
        }
    }

    #[test]
    fn asks_properly_and_reads_the_answer() {
        let body = r#"{"id":1,"trackName":"Paper Boats","artistName":"A","albumName":null,
            "duration":180.0,"instrumental":false,"plainLyrics":null,
            "syncedLyrics":"[00:01.00]rain","new":{}}"#;
        let (address, requests) = server(vec![answer("200 OK", "", body)]);
        let record = Lrclib::at(&address, TIMEOUT).get(&song()).unwrap().unwrap();
        assert_eq!(record.synced_lyrics.as_deref(), Some("[00:01.00]rain"));
        assert_eq!(record.duration, Some(180.0));

        let request = &requests.join().unwrap()[0];
        assert!(request.contains("duration=180"), "{request}");
        assert!(
            request.contains("artist_name=%E0%B4%AE%E0%B4%B4"),
            "{request}"
        );
        assert!(request.contains("%26"), "{request}");
        assert!(request.contains("NoStatic/"), "{request}");
        assert!(
            request.contains("github.com/noeljj77/NoStatic"),
            "{request}"
        );
    }

    #[test]
    fn searches_with_any_words() {
        let body = r#"[{"trackName":"Paper Boats","artistName":"A"}]"#;
        let (address, requests) = server(vec![answer("200 OK", "", body)]);
        let records = Lrclib::at(&address, TIMEOUT).any("paper & a").unwrap();
        assert_eq!(records[0].track_name, "Paper Boats");
        let request = &requests.join().unwrap()[0];
        assert!(request.contains("/api/search?q=paper"), "{request}");
        assert!(request.contains("%26"), "{request}");
    }

    #[test]
    fn not_found_is_an_answer() {
        let not_found = answer("404 Not Found", "", r#"{"statusCode":404}"#);
        let (address, _) = server(vec![not_found.clone(), not_found]);
        let mut lrclib = Lrclib::at(&address, TIMEOUT);
        assert_eq!(lrclib.get(&song()), Ok(None));
        assert_eq!(lrclib.search("a", None), Ok(Vec::new()));
    }

    #[test]
    fn errors_are_not_answers() {
        let (address, _) = server(vec![
            answer("429 Too Many Requests", "Retry-After: 42\r\n", ""),
            answer("500 Internal Server Error", "", "{}"),
            answer("200 OK", "", "<html>not json</html>"),
        ]);
        let mut lrclib = Lrclib::at(&address, TIMEOUT);
        let limited = lrclib.get(&song()).unwrap_err();
        assert_eq!(limited.retry_after, Some(Duration::from_secs(42)));
        assert!(lrclib.get(&song()).is_err());
        assert!(lrclib.search("a", None).is_err());
    }

    #[test]
    fn gives_up_on_a_silent_or_missing_server() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let mut lrclib = Lrclib::at(&address, Duration::from_millis(200));
        assert!(lrclib.get(&song()).is_err());
        drop(listener);
        assert!(lrclib.get(&song()).is_err());
    }
}
