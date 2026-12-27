"""Zero-dependency Python SDK for the Rook isolated browser (MCP 2025-11-25)."""
from .client import RookBrowser, RookError, RookPage

__all__ = ["RookBrowser", "RookPage", "RookError"]
