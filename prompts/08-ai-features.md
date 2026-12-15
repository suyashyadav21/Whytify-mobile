# 08 – Opt-in AI features

PROMPT (paste everything below):

GOAL: Optional AI features that respect privacy.

BUILD: an "AI" Settings page, OFF by default, with two backends: local Ollama
(default) and bring-your-own API key. Features:
1. Natural-language playlist builder ("rainy night drive, 90s"). The model
   returns song queries, which are resolved through the providers and shown as
   a preview before saving.
2. Mood mixes on Home.
3. Tag cleanup suggestions for local files (never applied without my click).

CONSTRAINTS: Follow AGENTS.md. Plan artifact first. Send only the prompt text
and song titles/artists I chose, never my listening history unless a separate
toggle says so. Show exactly what will be sent before sending. API keys go in
the OS keychain.

DONE WHEN: the app works fully with AI disabled, docs/PRIVACY.md describes each
AI request, and the Definition of done passes.
