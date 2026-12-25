# Security

Eyeline shows your screen to an AI and, if you allow it, lets it use your mouse and keyboard. So a hole in it matters.

Please report one privately: on the page of this repository, **Security**, then **Report a vulnerability**. Do not open a
public issue for it. Say what somebody could do with it and how to see it happen.

Good places to look:

- the token and who may talk to the local address (`src/token.rs`, `src/server.rs`)
- the switch that allows clicking and typing, which no AI may turn on (`src/control.rs`, `src/settings.rs`)
- what a web page or another program on the same computer could make the engine do
- text on the screen that makes an AI do something that nobody ordered

Only the newest version gets fixes.
