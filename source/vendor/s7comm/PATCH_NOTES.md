# Golden parity patches

This directory vendors `s7comm` 0.1.0 under its MIT/Apache-2.0 license.

The local patch is deliberately limited to requests captured from the Golden C# S7.Net 0.17.0 client:

- keep PDU reference 0 for sequential requests;
- request MaxAmq caller/callee capacity 3/3 in Setup Communication;
- order COTP parameters calling TSAP, called TSAP, TPDU size and use connection reference `0x002E`.

`examples/wire_proxy.rs` records both clients against the same loopback S7 server. `scripts/compare_wire_frames.py` compares their five request frames byte-for-byte; no references or fields are normalized.
