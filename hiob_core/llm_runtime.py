"""Shared LLM runtime — model routing, prompt loading, critic loop,
streaming previews, cost cap enforcement, and Langfuse tracing.

This is the substrate every role call goes through. Pulling it out of
team_orchestrator keeps the orchestrator readable and makes the SV-bar
upgrades (P1–P3) testable in one place.
"""
from __future__ import annotations

import json
import os
import time
from typing import Any, Callable

from openai import OpenAI

from ._llm_support import (
    _is_usable_dir,
    _resolve_prompt_dir,
    load_prompt,
    load_localized_prompt,
    resolve_model,
    _claude_cli_command,
    _run_claude_cli,
    _anthropic_cli_json,
    _qwen_json,
    _qwen_repair_result,
    _anthropic_json,
    _anthropic_vision_json,
    _anthropic_repair_json_text,
    _langfuse,
    langfuse_log,
    llm_json,
    _openai_json,
    _gemini_json,
    llm_vision_json,
    llm_json_cached,
    _usage_tokens,
    _completion_result,
    _stream_chunk_content,
    _emit_stream_partial,
    _openai_stream_json,
    _provider_client,
    estimate_cost_cents,
    cost_line_item,
    _is_claude_model,
    _claude_cli_model,
    _strip_json_fence,
    _parse_json_text,
    _parse_json_object,
    _require_json_object,
    _chat_messages,
    _chat_kwargs,
)

_QWEN_PLUS_MODEL = "qwen3.7-plus"
_QWEN_OPENAI_BASE = (
    "https://ws-15myo7yelloeewav.ap-northeast-1.maas.aliyuncs.com/"
    "compatible-mode/v1"
)
_GEMINI_OPENAI_BASE = "https://generativelanguage.googleapis.com/v1beta/openai/"

# --------------------------------------------------------------------
# Prompt loading — prompts live in git, not in DB.
# --------------------------------------------------------------------

_PROMPT_DIR = _resolve_prompt_dir()
_PROMPT_CACHE: dict[str, str] = {}


TIER_ENV = {
    "cheap":   ("HIOB_CHEAP_MODEL",   "qwen3.6-flash"),
    "default": ("HIOB_DEFAULT_MODEL", _QWEN_PLUS_MODEL),
    "premium": ("HIOB_PREMIUM_MODEL", "qwen3.7-max"),
}


class JsonRepairError(ValueError):
    def __init__(self, message: str, *, tokens_in: int = 0, tokens_out: int = 0):
        super().__init__(message)
        self.tokens_in = int(tokens_in or 0)
        self.tokens_out = int(tokens_out or 0)


_LANGFUSE_CLIENT = None
_LANGFUSE_INIT_TRIED = False


_CACHE_TTL_DEFAULT = 3600  # 1 hour
