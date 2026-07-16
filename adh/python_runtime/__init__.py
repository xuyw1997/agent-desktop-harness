"""Trusted Python runtime protocol primitives.

The worker and execution service are implemented in Stage 5/6; Stage 1 owns their DTO framing.
"""

from .protocol import FrameDecoder, FramingError, encode_frame

__all__ = ["FrameDecoder", "FramingError", "encode_frame"]
