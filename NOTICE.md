# Provenance Notice

OverField-LH is an independent server for the OverField CN `1.1.12.0` client, written in Rust.

## What the rules are based on

- The client itself: its message definitions, enums and the requests it sends.
- The game's own data tables and texts. They are read at run time from files the player supplies and are not part of this repository.
- Public player documentation, such as the player wiki, and records of the original service made by its players.
- Decisions made for this project wherever no source states what the original did. These are marked in the code as local rules.

## Credits

[`byzp/of-ps`](https://github.com/byzp/of-ps), a Python server published under the AGPL-3.0, helped the early stage of this project, when evidence about the game was still being collected and there was no runtime or backend of its own yet. We thank its contributors.

Some parts of the `W5.x.x` versions came from that project. `W6.0.0` renews the core and replaces them with this project's own work.

## License

The source code is licensed under the Apache License 2.0, see [LICENSE](LICENSE). OverField, its data, artwork and trademarks belong to their owners. This project is not affiliated with them.
