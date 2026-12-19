//! The gallery's HTTP client, for the examples' remote images. gpui brings none of its own, so this
//! is a small one on reqwest's blocking client, each request on a thread of its own.

use std::{thread, time::Duration};

use futures::{AsyncReadExt, FutureExt, channel::oneshot, future::BoxFuture};
use gpui::http_client::{
    AsyncBody, HttpClient, RedirectPolicy, Request, Response, Url,
    http::{HeaderValue, header::USER_AGENT},
};

pub struct Http {
    user_agent: HeaderValue,
}

impl Http {
    pub fn new(user_agent: &'static str) -> Self {
        Self {
            user_agent: HeaderValue::from_static(user_agent),
        }
    }
}

impl HttpClient for Http {
    fn user_agent(&self) -> Option<&HeaderValue> {
        Some(&self.user_agent)
    }

    fn proxy(&self) -> Option<&Url> {
        None
    }

    fn send(
        &self,
        request: Request<AsyncBody>,
    ) -> BoxFuture<'static, anyhow::Result<Response<AsyncBody>>> {
        let user_agent = self.user_agent.clone();
        async move {
            let (parts, mut body) = request.into_parts();
            let mut bytes = Vec::new();
            body.read_to_end(&mut bytes).await?;
            let policy = parts.extensions.get::<RedirectPolicy>().cloned();
            let redirects = match policy.unwrap_or_default() {
                RedirectPolicy::NoFollow => reqwest::redirect::Policy::none(),
                RedirectPolicy::FollowLimit(n) => reqwest::redirect::Policy::limited(n as usize),
                RedirectPolicy::FollowAll => reqwest::redirect::Policy::default(),
            };
            let (tx, rx) = oneshot::channel();
            thread::spawn(move || {
                let response = (|| -> anyhow::Result<Response<AsyncBody>> {
                    let client = reqwest::blocking::Client::builder()
                        .redirect(redirects)
                        .timeout(Duration::from_secs(60))
                        .build()?;
                    let mut headers = parts.headers;
                    headers.entry(USER_AGENT).or_insert(user_agent);
                    let response = client
                        .request(parts.method, parts.uri.to_string())
                        .headers(headers)
                        .body(bytes)
                        .send()?;
                    let mut builder = Response::builder().status(response.status());
                    for (name, value) in response.headers() {
                        builder = builder.header(name, value);
                    }
                    Ok(builder.body(AsyncBody::from(response.bytes()?.to_vec()))?)
                })();
                let _ = tx.send(response);
            });
            rx.await?
        }
        .boxed()
    }
}
