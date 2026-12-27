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

## The core of this project

OverField-LH is a server of its own, written in Rust. From its first commit (December 8, 2026) it had its own reader for the game's data tables and its own save format, and its message definitions were extracted from the client itself.

By December 9, 2026 this core already had the main systems of the game: combat and dungeons, characters and gear, exploration and chests, quests, events, wishes, the garden, life skills, fashion, companions, items and shops. They run on the game's own data and are the base of every later version.

## Where `of-ps` comes in

The role of `byzp/of-ps` was meant to stay within the early research stage, before `W0`: while evidence about the game was still being collected, the project used Python server parts that came from it. The project owner chose `of-ps` because it had already mapped more of the game at that time, and the project made further changes of its own to fit its needs.

`W0` is where the project started building its new backend, the core described above, without `of-ps`.

Between `W4.9` and `W5.0` that scope was not kept. AI agents added a policy module with rules taken from `of-ps` to the existing core. It mostly handled the first steps of a new account, and covered:

- **New accounts:** the starting items, the default avatar, phone wallpaper and phone case, the functions unlocked when leaving the guide space, and the position of the first arrival.
- **Rewards:** the four chests of the guide space, four hidden chests in the first world, the reward for unlocking an area, and the reward table of the star tree.
- **Unlocks:** when daily tasks open, the functions or quests that follow certain quests, and the table of which map belongs to which world.

In the same period, how some quests count progress, the story rewards and the chapter order were also checked against `of-ps`.

One more rule sat outside that module, and had been there since `W3.4`: the default state of the flags on the map. It matched `of-ps` even in its odd exceptions, so it is treated as taken from there.

In these areas the influence was clear.

## How it was found

The review of December 26, 2026 opened `of-ps` for comparison only, in these steps:

1. **Reading this project's own records:** searching the code, the documents and the whole commit history for the name `of-ps`, including places that had been renamed. This pointed to the policy module.
2. **Checking each value:** every value written into the policy module, then a search for the constants of `of-ps` in the rest of the code. Two questions for each: does it appear in `of-ps`, and does the game's own data prove it? A value that appears in `of-ps` and is not proved by the game's data was replaced, except for one rule that the game's story confirms, named below.
3. **Comparing function by function:** by the data tables, fields and numbers a function uses, not by its name. This found the map flag rule. After the replacement, no run of four or more identical lines was left.
4. **Scanning number sequences:** tables of items, quests and rewards keep their sequence of numbers even when they are renamed or moved to another language. The scan takes every run of five consecutive numbers in the code, SQL, JSON and documents, keeps those with at least three different numbers of three digits or more, drops runs that only count up, and compares them with every version in the public history of `of-ps`.

The same scan, run on three points in time:

| Version | Matching sequences |
|---|---|
| The core on December 9, 2026 | 0 |
| `W5.0` | 20, of which 15 in the policy module |
| `W6.0.0` | 1 |

The one left in `W6.0.0` is the table of region codes inside collection item ids (`1001 51 1002 52 1003`). Counting those items per region code in the game's data gives exactly the totals the game states for each map, so it was kept.

**One rule is the same in both and was kept:** the tutorial wish of a new account always gives Shi. The game's story shows it: `Gacha_QuestUnlock` in `GlobalConfig` ties this wish (`2000`) to quest `100013`, and the dialogue that ends that quest (`Dialog100013_End_0`) opens with Shi introducing herself to the captain. The project owner, who played on the original server, confirms it as well.

None of these steps is enough alone: the number scan missed the map flag rule, and the comparison by function caught it. That is why they were used together.

You can repeat these steps with the `W6.0.0` source and the public history of `of-ps`.

The earlier repositories and their commit history have been kept, but they are not public. If you need them to verify the results for the older versions, please contact the project owner: open an issue that asks for access, and the owner will arrange the rest with you in private.

## What was done about it

The project owner found this while reviewing the source code and closed the repository for the time being. `W6.0.0` removed the module, wrote the map flag rule again from the game's data and restored the credit. The items above are now read from the game's data, follow the project's own rules, or no longer exist. If you see something that was missed, please open an issue and point to the place. We will check it and replace it.

## License

The source code is licensed under the Apache License 2.0, see [LICENSE](LICENSE). OverField, its data, artwork and trademarks belong to their owners. This project is not affiliated with them.
