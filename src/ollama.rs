use crate::agent::ModelClient;
use crate::types::Message;
use anyhow::{Context, Result, anyhow};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct OllamaClient {
    base_url: String,
    model: String,
    temperature: f32,
    http: Client,
}

impl OllamaClient {
    pub fn new(
        base_url: impl Into<String>,
        model: impl Into<String>,
        temperature: f32,
    ) -> Result<Self> {
        let http = Client::builder()
            .timeout(Duration::from_secs(300))
            .build()
            .context("failed to build HTTP client")?;

        Ok(Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            model: model.into(),
            temperature,
            http,
        })
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    pub fn set_model(&mut self, model: impl Into<String>) {
        self.model = model.into();
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }
}

impl ModelClient for OllamaClient {
    fn chat(&mut self, messages: &[Message]) -> Result<String> {
        let url = format!("{}/api/chat", self.base_url);
        let payload = OllamaChatRequest {
            model: self.model.clone(),
            messages: messages.to_vec(),
            stream: false,
            format: "json".to_string(),
            options: OllamaOptions {
                temperature: self.temperature,
            },
        };

        let response = self.http.post(&url).json(&payload).send().map_err(|error| {
            anyhow!(
                "failed to reach Ollama at {url}: {error}\n\nStart Ollama and pull the model with:\n  ollama serve\n  ollama pull {}",
                self.model
            )
        })?;

        let status = response.status();
        if !status.is_success() {
            let body = response
                .text()
                .unwrap_or_else(|_| "<failed to read body>".to_string());
            return Err(anyhow!(
                "Ollama returned HTTP {status}: {body}\n\nCheck that the model is installed:\n  ollama pull {}",
                self.model
            ));
        }

        let body: OllamaChatResponse =
            response.json().context("failed to parse Ollama response")?;
        Ok(body.message.content)
    }
}

#[derive(Debug, Serialize)]
struct OllamaChatRequest {
    model: String,
    messages: Vec<Message>,
    stream: bool,
    format: String,
    options: OllamaOptions,
}

#[derive(Debug, Serialize)]
struct OllamaOptions {
    temperature: f32,
}

#[derive(Debug, Deserialize)]
struct OllamaChatResponse {
    message: Message,
}
