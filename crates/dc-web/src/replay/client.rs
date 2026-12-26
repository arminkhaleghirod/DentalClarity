//! Stand-ins for the parts of `gloo_net::http` the app uses. A request goes
//! to [`super::answer`] instead of the network, so the API code above it
//! runs unchanged.

use super::Reply;
use gloo_net::Error;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Delete,
}

pub struct Request {
    method: Method,
    path: String,
    body: Value,
}

impl Request {
    fn new(method: Method, path: &str) -> Self {
        Self {
            method,
            path: path.to_owned(),
            body: Value::Null,
        }
    }

    pub fn get(path: &str) -> Self {
        Self::new(Method::Get, path)
    }

    pub fn post(path: &str) -> Self {
        Self::new(Method::Post, path)
    }

    pub fn put(path: &str) -> Self {
        Self::new(Method::Put, path)
    }

    pub fn delete(path: &str) -> Self {
        Self::new(Method::Delete, path)
    }

    /// Headers carry the CSRF token and content types, which only a server
    /// needs.
    pub fn header(self, _name: &str, _value: &str) -> Self {
        self
    }

    pub fn json<T: Serialize + ?Sized>(mut self, body: &T) -> Result<Self, Error> {
        self.body = serde_json::to_value(body)?;
        Ok(self)
    }

    /// Uploads are not part of the demo; the endpoint refuses them.
    pub fn body<T>(self, _body: T) -> Result<Self, Error> {
        Ok(self)
    }

    pub async fn send(self) -> Result<Response, Error> {
        super::answer(self.method, &self.path, self.body)
            .await
            .map(Response)
    }
}

pub struct Response(Reply);

pub struct Headers<'a>(&'a Reply);

impl Headers<'_> {
    pub fn get(&self, name: &str) -> Option<String> {
        self.0
            .headers
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.clone())
    }
}

impl Response {
    pub fn status(&self) -> u16 {
        self.0.status
    }

    pub fn ok(&self) -> bool {
        (200..300).contains(&self.0.status)
    }

    pub fn headers(&self) -> Headers<'_> {
        Headers(&self.0)
    }

    pub async fn json<T: DeserializeOwned>(&self) -> Result<T, Error> {
        Ok(T::deserialize(&self.0.body)?)
    }

    pub async fn binary(&self) -> Result<Vec<u8>, Error> {
        Ok(self.0.bytes.clone())
    }
}
