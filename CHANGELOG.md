# Changelog

All notable changes to OverField-LH-Core are documented in this file.

Versions follow `W<generation>.<update>.<patch>`: the first number changes when the core is renewed, `W6.x.0` is a large update or fix, `W6.x.y` is a hotfix or small patch for it. The leading `W` is required, because the Launcher compares it when it decides which version is newer.

## [W6.2.3] - 2027-01-02

### Fixed
- **The four chests of the opening test** hold what they held in the original game: 10 gold, 100 gold after the first battle, 10 Starstones, and 1,000 gold after the second battle. They used to hold random weapons, clothes or materials.
- **The reward of a story dungeon** comes once, from the button for finishing all of its tasks, as in the original game. Every win used to pay it again. You can still play a finished dungeon as often as you like.
- **Two servers on one PC** can no longer open the same port without an error, which could connect the game to the wrong one. The error now names the port.
- **An emptied save** (0 bytes) is left as it is by the tools packaged with the server, so what remains next to it is not lost.

### Changed
- **Common chests of the world** follow the game's own reward tables. A chest holds one armor, two armors, one weapon, one of each, or two armors and a weapon, at random. Gold is 10 to 90 instead of 100 to 700, energy drinks are new, and materials such as cloth and wood replace the toys. Armor no longer has to be a kind you have had before, and neither do thirteen kinds of weapon. The game does not give the odds: how often each combination, quality and material comes is the project's own rule.

## [W6.2.2] - 2027-01-01

### Fixed
- **Star tree tasks** give one star symbol each, always the symbol of the tree the task belongs to. Claiming several at once gives one for each. They used to give a single prayer stone instead, however many were claimed.
- **The core reward of a finished star tree** is the ten limited tickets its screen shows, and it needs every node of the tree. It used to be a prayer stone.
- **The newcomer event** marks a milestone as claimed only when you claimed it. Claiming one used to show others as claimed too, so they could not be opened.
- **Claimed event tasks stay claimed** after you log in again. Newcomer tasks used to go back to "not done", and the daily dessert lost its "claimed" button.

### Changed
- **Rewards you missed** in the star trees are given the next time you log in: one symbol for each task and ten tickets for each core reward you claimed in an older version. You keep the prayer stones you got instead.

## [W6.2.1] - 2026-12-31

### Fixed
- **Limited banners** (characters, photos and the newcomer's choice) count their guarantee the way their rules in the game say. Only the limited one starts the count again. An SSR that is not the limited one used to start it again too, so the limited one could take up to 139 draws; now it always comes within 70.

### Changed
- **After an SSR that is not the limited one**, the next SSR is an even chance again. It used to be the limited one for certain, which the rules in the game do not say. If your save already holds such a certain draw, you keep it until it is used.

### Known limitations
- Draws already made are not counted again. If an SSR started your count again before this version, it goes on from where it is now.

## [W6.2.0] - 2026-12-30

The stable version of `W6.2.0-preview`. It has everything listed there, and these changes.

### Fixed
- **Scenic spots** give their four photos on the first visit. The server could not read the kind of reward they use and gave nothing. Spots you have already visited give their missing photos the next time you log in.
- **Chat:** a message you send shows once instead of twice, and a private message no longer opens a talk with yourself. Other players see your badge and avatar frame beside it.
- **Server log:** a top-up that the server refuses on purpose is no longer written down as a server error.

### Changed
- **Life skill achievements and star badges:** a reward that cannot be paid is refused instead of being marked as claimed. None of their rewards in the game's data is like that, so nothing changes in play. A new test checks at every level that the rewards named by the data can be paid. The only exception is a badge of a later Abyss season that the game's makers marked as a test item.

### Known limitations
- Treasure maps, the Abyss ranking and dice are tested automatically, but have had little play in the real game.
- The page of the anniversary shop still needs a mod that is not released yet. Its activities count without it.
- Saves get one new table. W6.1.0 can still open them.
- Other players in a room do not see your potion effects.

## [W6.2.0-preview] - 2026-12-28

A preview: the automatic tests pass, but most of it has not been played in the real game yet.

### Added
- **Treasure maps** lead to a real place. Each map you own points at one gathering point in a world you have opened, and digging there gives furniture fragments, utensil fragments or a book chapter, or only rubble when nothing is found. A dig always uses up its map. How the original server chose places and amounts is not known. In this project the place and the kind of find are random, a normal map gives 2 fragments and an advanced one 12, and a chapter always comes alone.
- **Abyss ranking and titles:** the first 50 of the highest difficulty wear a title beside their name, which can be hidden in the settings. The players of the original server are gone, so only players of your own server are ranked.
- **Dice:** players who stand together and throw within five seconds of the first throw play one game. The most pips win, and equal pips are a draw. The game does not say how long a round lasts or who wins, so both are the project's own rules.
- **Anniversary shop:** its activities are open again until the end of 2028: ten sign-in days with 50 coins in all, and one named monster a day for 10 coins. The game checks the date of the shop page on its own, so the page also needs a mod, which is not released yet.

### Fixed
- **Gomoku** against the computer gives its reward for game coins: once for each coin, for at most three.
- **Game coins** come back: six the first time, then one every three hours while you have fewer than six.
- **Picking up single drops** no longer takes the wrong item, or none, after the first pick.
- **The first find of a gathering item** shows its reward window again. Later finds do not.
- **Pets:** the game no longer says that the pet bag is full before the first catch.
- **Chests that are already empty** disappear instead of answering with an error each time.
- **Challenges in the world:** when the server refuses one, the game ends it, so the others can be started again.
- **The phone** no longer shows the lowest drop rate. Drops themselves have not changed.
- **Server log:** the count of small moons you collected was written down as a server error although it had worked.

### Known limitations
- Saves get one new table. W6.1.0 can still open them.
- Other players in a room do not see your potion effects.

## [W6.1.0] - 2026-12-28

### Changed
- **Changing your name** costs 10 starstones, the price in the game's data. The first name of a new account is free, and so is confirming the name you already have.
- **Dyeing:** after five dyes without the guaranteed colour, the next one is guaranteed, as the text in the game says. It used to take ten.
- **Boss Rush** follows its rules in the game. Every day at 05:00 in China your tickets go back up to three; more than three are kept. A challenge costs one ticket and lasts an hour. In that hour any number of teams can fight the same boss, which keeps its wounds, and each character fights once. Afterwards all characters are free again, and the better result counts.
- **Story chapters** of new accounts ask for the chapter before and for an explored world on the server too. The game already showed both conditions, so normal play does not change.
- **Capsule machines:** the four that were hidden are open like the others: Starlight, Sunflower, Cute Maid and Dragon Boat Festival.
- **Four weapons from the Rota banner** can drop from chests and monsters once you have had one of them, as the banner's rules in the game say: the octopus spear, the electronic pet, the pumpkin lantern and the plush snake staff. Chests and monsters used to leave them out.
- **Boss Rush ranking:** your total score gets a rank, and the reward for it comes by mail with the first login after the season ends. The players of the original server are gone, so the scores to beat are the 2,505 that the game's own data adds to every season. The data gives them in groups with a lowest and a highest score; spreading each group evenly between the two is the project's choice.
- **Prayer miracles** that come and go now appear in the world, three a day in each map that has them, changing at 05:00 in China. The game shows them only when the server names them, and it never did. Touching one sets its small moons free, and each of those brings a wish stone once. The game says neither how many appear nor for how long, so three a day is the project's own.
- **Wish fragments** come from 21 everyday things, such as gathering, mining, fishing, cooking, crafting, opening a chest or defeating a monster. Each brings 50 once a day, and the two daily tasks that ask for 300 and 600 of them count now. The game says that these things can bring fragments by chance, but not how many or how often. A sure 50 once a day is the project's own rule.

### Fixed
- **Boss Rush** can be opened. The game asks the server which season is running, the server gave no answer, and the page said "coming soon". Results were also refused in nearly every real fight, and a running season looked as if it was over.
- **Transformation and hide-and-seek potions** can be used. All eleven answered with an error. Their effect lasts as long as their name says and is still there after logging in again. Drinking another one of the same kind adds its time.
- **Tasks and achievements that never counted:** vitality spent, gold spent on characters, gear, skills, friendship, life skills and fashion, energy spent on quick sweeps, days logged in, failed cooking, fallen characters, making furniture, and beachcombing. Days that a save has already recorded count from the next login. The others start from zero, or from what an imported save brought along.
- **Counted by mistake:** taking furniture in hand no longer counts as making it, picking up a monster's drop no longer counts as beachcombing, and crafting with an energy discount counts only the energy that was paid.
- **Battle pass:** exploration and clearing an Abyss stage count in the two seasons that ask for them. The task for two wish tasks counts too: they are the daily tasks.
- **Redemption codes:** two of the hidden codes were longer than the 12 characters the game lets you type. They have shorter names now.
- **World chests** left out about half of your weapon and armor kinds when you had an even number of them. Now every kind you have had can drop. How often gear drops and its quality stay the same.
- **Server log:** a new food or potion effect was written down as a server error although it had worked.

### Known limitations
- Other players in a room do not see your potion effects.
- The Dragon Boat Festival capsule machine has no cover, title or background, and the game shows question marks instead. This client does not contain its pictures. Drawing works.
- Two of the 23 things that can bring wish fragments do not count yet: staying at a beacon, and likes for your garden from other players.
- The Boss Rush friend ranking stays empty.

## [W6.0.2] - 2026-12-28

### Fixed
- **Playing past the daily reset** (05:00 in China, 04:00 in Vietnam) no longer shows "the game was updated, log in again" and returns you to the login screen. The server used a message meant for changed game data to announce the new day. Daily tasks and events still refresh at that time, and shops at their own, midnight in China.

## [W6.0.1] - 2026-12-28

### Changed
- **Logging in after a long break** starts on the Rota plaza, at the same point as "Leave stuck", whichever world you left from. The game's own data sets the limit to ten minutes. A shorter break, or a lost connection, still returns to the last place. New accounts stay where they were until they can switch channels.
- **Dismantling gold gear** returns its top chip in 5% of cases, as the game's data says. The first versions misread that table and always gave every material. W5.2.0 corrected the others but kept this chip at 100%, following the time before 28 October, while the data of this client is from after that date.
- **Catching creatures** can now fail. Before, every throw succeeded. The chance grows as the creature loses health and depends on the catcher; the quantum one always works, as its text in the game says, and a seasonal one works better in its season. A missed throw uses up the catcher. The game does not state these odds, so they are the project's own, and they are low.

| Catcher | Full health | Almost defeated |
|---|---|---|
| Prototype | 3% | 15% |
| Seasonal, other seasons | 4.5% | 18% |
| Seasonal, its own season | 7.5% | 24% |
| Rota standard | 9% | 27% |
| Quantum | 100% | 100% |

### Fixed
- **Catching creatures** accepts only catchers. A wrong request could use up another item or catch a creature for free.

### Known limitations
- Visits to the plaza are not saved as the last place, as before. Logging in again within ten minutes returns to the last world or your own channel.
- Some battle pass tasks and achievements do not count yet, among them spending vitality, praying, and exploration and Abyss stars in the battle pass. They are planned for `W6.1.0`.

## [W6.0.0] - 2026-12-27

A renewed core. The `W5.x.x` versions brought the game back to a playable state; this one writes many of their rules again from the game's own data and fixes what came to light on the way. Credits are in [NOTICE.md](NOTICE.md). Existing saves keep everything they own, and there is no new save migration.

Parts of the earlier `W5.x.x` versions had provenance problems. In the early stage, backend work done by AI agents was not reviewed closely enough, and the agents used reference material from outside the project on their own. Those parts had not fully followed a clean-room process and risked falling under the licenses of other projects. The project owner found this in a later review, and `W6.0.0` implements those parts again and moves the project towards a clean-room process.

This is a game preservation project, so "clean room" is defined here in that sense: following the original game as closely as possible, without using code from other server projects and without learning from them.

**Note:** "as closely as possible" means within the project owner's ability. It is not a guarantee that the original experience is restored 100% in the literal sense.

### Changed
- **New accounts** start with full vitality, full drop points and the default avatar, frame, wallpaper and phone case. They no longer receive a pack of toys and tickets.
- **Guide space:** the two chests and the two battle chests use the same loot rules as every other chest. Leaving the guide space unlocks all sixteen functions the game lists for a new account.
- **End of the prologue** opens daily tasks, the wish tree and the photo wall together.
- **Story 1-6** opens the game hall. New accounts never got it before; accounts already past 1-6 get it with the next login.
- **Events:** once the end of the prologue has unlocked events, the next story visit to a world starts its first one.
- **Area devices** no longer pay 300 EXP, 10 starstones and 1,000 gold. The achievements for unlocking areas still pay.
- **Hidden chests** of the first world all follow the hidden chest rule. Four of them had fixed contents.
- **Training dungeons** roll how many pieces a run gives, then the quality of each piece. Only the qualities the dungeon shows can drop, and gold starts at tier IV. A run gives at most two gold pieces and never the same one twice; a 3x run counts as three, so up to six. Each piece also rolls its own level around the tier; tier VI reaches 100, and very rarely 101. The game does not state these odds, so they are the project's own.
- **Training dungeon materials** are no longer multiplied. The energy drink dungeon pays the amounts recorded on the public wiki: 8 or 9 medium bottles at tier I, up to 13 to 15 large ones at tier VII, and the same from tier VIII on, where no record exists. Every other material pays what the game shows, one of each. Experience and gold keep the amounts the game shows, as before.
- **Top-ups** are always refused: nothing is charged and nothing is given. The battle pass used to unlock its paid track for free when the buy button was pressed. A pass that was already unlocked stays unlocked.
- **Redemption codes:** two placeholder codes that did not come from the game are gone. What they already gave stays. A few new ones are waiting to be found, each good once per account. The game now says whether a code does not exist or was already used.
- **Star tree:** what a node gives is read from its own text. Nodes `(2, 2)` and `(1001, 34)` can now be activated.

### Fixed
- The waterwheel in the first world stays on the map after its quest.
- **Training dungeons** drop the 48 weapons the game ties to having had one before. They never dropped, not even for players who own them. Any quality counts, and a dismantled weapon still counts.
- **3x runs** roll three unrelated rewards. The second and third used to repeat most of the first.
- **Newcomer event:** 29 of its 70 tasks waited for things the server never counted, such as changing the captain, strengthening gear, raising a skill, dyeing an outfit or switching channels. All of them count now. Breakthroughs, skills, strengthened gear, posters, star symbols, life skills and cleared dungeons that a save already has count as well. Two battle pass tasks, exploration gathering and dyeing, had the same problem.
- **Star tree tasks:** 314 of the 445 tasks never counted: files, data, tapes, books, crystals, photos, collectibles, portals, scenic spots, mutated spaces, monsters and gathering in each world. All of them count now. What a save has already found counts from the next login, and an imported save keeps the counts of the original server. Monsters, gathering and mutated spaces were never recorded per world, so on other saves those start from zero.
- **Character achievements** count. All 288 of them, and the 174 long-term ones about breakthroughs, stood still, so their badges could not be claimed. Level, stars and breakthroughs that a save already has count from the next login. Fights and fights as captain were never recorded per character, so they start from what an imported save brought along, or from 0. A won fight is a battle in the world, a map mission that asks to defeat every enemy, or a cleared dungeon.
- **Rifts can be found.** A finished expedition has a 25% chance to find one; the game says that there is a chance but not how high, so the number is ours. The area decides which of the three rifts it is. It stays open for 48 hours, and a player has one at a time. Before, no expedition ever found one, and the server opened a rift that nobody had found.
- **Food has an effect.** Eating used up the food and did nothing else. Now its effect starts for the time in the game's data, 15 minutes for every normal dish, and the cooking skill for longer effects adds 10% to 55%. Each kind of effect runs once: another dish of the same kind takes its place, and the same dish starts its time again. Effects that still run come back after logging in again.
- **Character portraits** unlock at level 20, as the game says. Characters that are already there get theirs with the next login.
- **Training rewards** go straight to the inventory. They used to go to the adventure bag, and a bag without enough room kept the chest shut.
- **Gift bags** give everything their text lists. Many of them gave only a part of it: the free daily bag, for example, left out its 1,000 gold. Another 40 could not be opened at all. Bags that roll give one prize each and roll again for every bag; several used to hand out every prize at once. Bags of choice give the chosen item, and nothing before one is chosen. The supply crate gives one module of the current world level, orange in 70% of cases, instead of all 120 at level 1. The game only says that orange is very likely, so that number is the project's own.
- **Strengthening gear** no longer inflates its stats. The game adds the bonus of the strength level by itself, but the server added it to the base value as well, again with every level. Modules got it in the wrong unit: an attack module of 19% could show more than 1,900%. Gear strengthened before this version gets its real value back with the next login, so a character that wore it becomes weaker.
- **Closing the game inside a dungeon** no longer empties the map. The next login still sent the dungeon's scene, so gates, markers and chests of the world were missing until the save was replaced. Logging in now ends the open run; a client that only lost its connection still goes back into it. Saves that are already stuck recover with the next login.

### Known limitations
- Inviting friends into a rift, online gomoku and a few social features answer that they are not available.
- Other players in a room do not see your food effects.
- Achievements for the total rating and for treasure collections do not count yet.
- The game client has the 3x choice for Sweep, but asks for a single run, so a sweep costs and pays one run.

## [W5.2.0] - 2026-12-26

A large correction of the rules behind life skills, rewards and drops. It includes everything in W5.1.1, which was not released separately. There is no new save migration, so W5.1.0 can still open a save played with this version.

### Fixed
- **Life-skill proficiency** comes from the quests of the current level, as the game's own tables define them: for example 200 for any successful dish (20 times) and 300 for a named dish (15 times) at cooking level 1. This covers cooking, fishing, making, handicraft and spinning, including failed dishes, studying a skill and eating food. It used to be a flat 10, 2 or 5 per action, about a thousand dishes per level. The small amount remains for actions that no quest pays for.
- **Dismantling gear** rolls the amount and the drop rate of every material from the game's tables. It used to give every material, always in the smallest amount. Gold gear keeps returning its top chip every time, as the original did before 28 October.
- **Craft goals:** making and handicraft counted towards each other's goals, and every handicraft or spinning craft counted as processing materials. Goals now follow the kind of recipe, and goals for the size of a fish count.
- **Life skills do what their text says:** extra success chance, fewer materials, a second dish, returned materials, restored energy, faster fishing, more fish of a size and extra garden likes. Every skill used to add the same small bonus. A campfire now helps only after its skill has been learned, as the game shows. Longer food effects are still missing, because food effects are not implemented.
- **Lucky gathering** gives the lucky reward, usually three items instead of one, up to the daily limit of each kind.
- **Main stats of dropped modules** follow the original ones: no critical stats on M set modules, critical rate possible on R, varied stats on single L modules, and attack or survival modules keep to their own kind of stat. Modules already owned stay as they are.
- **Fishing** costs 1 energy per finished cast, fish have a random size within their range, and some species bite only by day or by night.
- **Supply box:** 1 starstone, sometimes 10, at most ten boxes a day. It used to give 10 every time without a daily limit.
- **Expeditions** bring back more the longer they take. Completing an area's collection gives 100 starstones instead of 50. Rifts give gold and cat coins, with a small chance of a gather island key or a ticket.
- **Training dungeons** roll one separate piece of gear per tier, and gold gear is rarer than blue. Higher tiers used to give copies of one piece.
- **World chests:** opening many chests a day no longer lowers the rarity. After 40 chests, each further one lowers the number of items and the gold by 1%, down to 10%.
- **Birthday mail:** the first login on the birthday set in the profile brings the birthday mail with its headdress, once per save.
- **Clearing read mails** keeps a mail whose items have not been claimed.
- **Collection book:** putting furniture or a utensil together uses up its fragments, as the game itself counts. They used to stay, so after the next login the claim button came back and only answered that the reward was already claimed. Furniture can be put together again with enough fragments; a utensil pays its reward once.

## [W5.1.1] - 2026-12-25

### Fixed
- **Long loading after login with many posters:** posters are now sent in their own messages (`GetPosterRsp`) instead of the bag notice. The game checked the red dots of every character again for each poster in a bag notice, which froze a save with about 3,500 posters for 30 seconds or more.
- **Activity gacha history** sends five records a page, the number the game sets in `Gacha_Record_Page_Count`, instead of ten. The rows used to run out of the panel and over the page number.
- **Different collectibles showed the same content:** picking one up opened the text of another one of the same type. The reply listed every item of that type already found in the scene, and the game opens a panel for each and stays on the last. It now lists only the item picked up, for every type of collectible.
- **Collectibles vanish when picked up:** files, items, books and data entries leave the scene at once, whether or not their reading reward has been claimed. The reward can be claimed in the reading panel, or from the map menu until the player leaves the scene. Rewards still unclaimed are paid when the player enters a scene or logs in, because the game shows every unclaimed item again when it builds a scene. Items used to stay until claimed, and stayed even then if the claim came from the map menu.

## [W5.1.0] - 2026-12-24

First update after `W5.0-BetaTest-1.0`. It corrects rewards, progress and saved state across the game.

### Upgrade notes
- **Saves move forward only.** Opening a save with this version applies migrations `0034` and `0035`. `W5.0-BetaTest-1.0` can no longer open that save, so keep a copy if you may want to go back. Launcher 1.1.0 makes one before it updates.
- **Running the server without the Launcher:** set `LH_CONTROL_TOKEN` if you use `--control-bind`. See "Control endpoint" below.

### Added
- **Save compatibility record (`0035_schema_compatibility.sql`):** from migration 35 on, every migration states the oldest server that can still open the save (`schema_compatibility.min_reader_version`). A server accepts newer migrations that declare it compatible and still refuses any other, including migrations without a record. Releases up to `W5.0-BetaTest-1.0` know nothing of this table and keep refusing newer saves.
- **Reading rewards:** documents, items, books and data entries that carry a reward can now be claimed after reading. Picking one up used to mark its reward as taken without paying it. Entries an older version already marked stay marked.
- **Catching up after a stall:** a client that falls behind on scene or party notices is sent the current room, and its party and beacon after missed social notices. The missed notices used to be lost. This does not run inside dungeons.
- **Receipt statistics:** `/local/runtime-state` reports how much space the stored request receipts take. Migration `0034_receipt_indexes_and_metadata.sql` adds their indexes and the time each request was recorded.

### Changed
- **Control endpoint:** `/shutdown`, `/local/bp-season` and `/local/runtime-state` now require the `X-LH-Control-Token` header to match `LH_CONTROL_TOKEN`, and answer `401` when no token is set. `LH_ALLOW_UNAUTHENTICATED_CONTROL=1` restores open access for local development. `/health` and `/photos/*` stay open on loopback. The Launcher sets the token by itself.
- **License:** the workspace and its crates declare Apache-2.0.

### Fixed
- **Repeated requests run once:** a request delivered twice now gets its first reply back and changes nothing, through one shared path (`settlement::recorded` / `record`). This covers temp pack drop and sort, equipment update and preset switch, collecting, life level up, sandbag hits, Koi tickets, dispatch start and cancel, pet capture, dye slot unlock and colorant select. Ignoring the result of a claim is now a compile or clippy error in the handlers.
- **Life level up** charges the price of the level being left instead of the next one, reads the right cost columns for fishing, and refuses to go past the last level.
- **Wish list** add, remove and read back work and are saved. Gifts to friends stay unavailable.
- **`GenericGameA`** no longer acknowledges commands it does not carry out. The preferred channel setting is saved and read back, paying for a dye slot charges and saves the slot, and resetting dye parameters gives a new pattern.
- **Inscriptions** are granted and sent as single pieces instead of a stack, which broke the weapon page of the bag. Attaching takes the owned piece (or one from an older save's stack), can move it from another weapon, and hands back the one it replaces. The three stars it needs are the strengthening level shown in the game, so weapons strengthened by the player are no longer refused.
- **Bag contents:** weapons missing from the game's own tables are no longer sent, and equipment saved at level 0 is shown at level 1.
- **Collectibles** are remembered when picked up, even if their reward is not claimed, and books, data entries, photos and crystals count towards exploration.
- **Collection book:** furniture and utensils can be claimed once enough fragments are collected. The server used to ask for the finished piece, which for furniture is the reward itself.
- **Pickup checks:** collectibles, moon pieces and emotion moons are only accepted in the scene they belong to, and a voice region already recorded keeps its original scene.
- **Daily tasks** of new accounts stay hidden, and their points cannot be exchanged, until the quest that unlocks them is done. A day change used to create them early.
- **Exchanging all daily points** exchanges as many steps as the points cover. The price rises along the way, and the server used to refuse the whole request when the points only covered part of it.
- **Sign-in event** lets the player claim every missed day up to the number of days logged in, and logging in counts the day.
- **Event quests and gift rewards** now check that the task is actually completed (and progress milestones check the required item balance in the same transaction as the payout) before granting rewards, counting progress already present in older saves and returning the original reply if a request is sent twice. Tasks whose conditions the server does not track yet remain claimable.
- **Regular event rewards** no longer fall back to another reward pool when asked for a pool the event does not have, verify eligibility (with daily event tasks resetting their progress each day), respect rewards already claimed under a wrong pool in older saves, and record daily completion atomically with the payout.
- **Rerun events** now resolve their event instance to the shared configuration while keeping saved claims and event lists separated per run, and newly opened regular events are sent to fresh accounts.
- **Area level up** now checks that all missions for the current area level are finished (counting collectibles, scenic spots, challenges, and riddles already recorded in older saves), returns the next level's mission progress, and replays the exact first reply on duplicate requests. Areas start at level 1, and areas saved at level 0 by older versions are corrected.
- **Timed challenges** now require an active start before finishing and clear the running timer only when a run finishes, resets, fails, or closes (leaving a scene or disconnecting no longer drops the timer), while keeping mid-run server restart recovery and riddle behavior unchanged. A reported time shorter than the time measured by the server is replaced by the measured one.
- **Single-team Abyss stages** with a time limit can only be cleared after the fight has started.
- **Scenic spot missions** now count strictly for the area that owns the scenic spot instead of matching an area with the same numeric ID, ignoring stale counts and completion flags from earlier versions without taking back already-leveled areas or rewards.
- **Garden decoration limit** now grows with the furniture-making storage skill (10,000 points per level), and going over it shows the limit message instead of a generic error. When the game sees there is no room, the piece stays in hand. If the server has to refuse the placement, the piece goes back to the bag.
- **Garden furniture counts** in the decoration list no longer drift below zero, and the total includes pieces already placed, so the remaining copies can still be placed after logging in again. Newly imported saves no longer count placed pieces twice.
- **Lifting a placed piece** in the garden or the plaza keeps it in hand. The server used to send the player the notice that removes it from the scene, which destroyed it.
- **Garden furniture missions** now count the number of placed furniture pieces instead of the garden layout score.
- **Item-collection missions and events** now keep earned progress even after the player spends the items, recording newly acquired items from gameplay rewards, mails, chests, quests, and events without double-counting replays.
- **Activity rewards** now reject claims for closed or unscheduled event instances and config IDs while still returning the original reply when a previously succeeded request is replayed, and consistently honor legacy regular-event claim records across claim checks and notices.
- **Newcomer support event (`1001`)** stays visible and continues reporting remaining task progress until both all progress milestones and all task rewards have been claimed.
- **Event reward buttons after re-entering the game** now show earned progress right away on login and daily reset (including multi-day login gift counts), while keeping already-claimed rewards from lighting up again.
- Two tests that failed at random on a busy machine now wait for the server instead of for a fixed time.

### Known limitations
- **Long loading after login with a large bag:** a save holding about 10,000 bag entries waits 30 to 40 seconds before the first scene opens. Small saves are not affected. Planned for W5.1.1.
- **Event tasks without tracking:** 25 kinds of event task condition are not counted by the server yet. Their rewards can be claimed without finishing the task, so that nobody is locked out.
- **Star tree nodes** `(2, 2)` and `(1001, 34)` are refused before any currency is taken.
- **Not available:** gifts to friends from the wish list.

## [W5.0-BetaTest-1.0] - 2026-12-18

### Added
- **First-Time Login & Day-0 Onboarding (`SceneGuide 100`):**
  - Added `init-account-slot` CLI subcommand and automatic Day-0 initialization on first login (`1001`/`1003`) starting in `SceneGuide 100` with starter explorer `101001 菲`, non-empty name fallback (`Explorer_<pid>`), and atomic `open_space` transition into `world9999` (`Rota` `Born[0]`).
  - Added default Day-0 profile initialization: Avatar Fei (`41101`), phone wallpaper `广场的天空` (`8000`), phone case (`7000`), and real `create_time_epoch` timestamp, without altering existing legacy profiles.
  - Added migration `0033_w48_onboarding_and_v2_recovery.sql` (`player_onboarding`, `player_onboarding_effects`, `player_rewarded_stories`) for origin routing and idempotent effect tracking.
- **Rules for new accounts**, the star tree and some chests, taken from another project and replaced later.
- **Treasure chests:**
  - Updated Riddle (`2001`/`2002`) chests to grant catalog `192×10` within the daily quota (`RiddleQuotaFallbackV1` fallback when quota is exceeded).
  - Synchronized `Staged` dynamic chest TTL handling between `SceneDataNotice` (`1016`) and `TreasureBoxOpenReq` (`1745`) so staged chests remain openable.
- **Gacha Authority & Legacy (`v2`) Recovery:**
  - Enforced per-account banner state gating (active pools such as `1000`/`9000` remain visible per account while `gacha_times < max_times`, closing individually when exhausted) plus the Day-0 tutorial single-pull window (`2000 X1 -> 102001`). See `w4_8_onboarding_and_gacha.rs`.
  - Added idempotent legacy `v2` recovery (`reconcile_v2_deferred_state_tx` and `reconcile_v2_treasure_boxes_tx`) restoring historical gacha records with preserved pity, deferred quests/archive/tutorial state, and 12 legacy treasure boxes without overwriting newer saves or duplicating items.
- **Newcomer Support Event (`菲的新人支援`):**
  - Added `activity_quest_day_achieves` lookup and `claim_activity_quest_day_batch` in `ActivityQuestRewardReq` (`1991`/`1992`) to support day-batch claims (`activity_id: 1001`, `param: 1..7`, `is_progress: false`) alongside individual achieve and progress milestone claims (`1990`/`1982`/`1400`).

### Changed
- **Release Polish & Repository Sanitization:**
  - Hardened `.gitignore` to exclude build artifacts, SQLite databases, logs, archives, binaries, external game catalogs/assets, wiki dumps, and secrets.
  - Parameterized all `--ignored` catalog/save integration tests and probe scripts via `LH_TEST_*` environment variables, removing personal machine paths from source, scripts, and docs.
  - Applied workspace-wide `cargo fmt --all` and verified `cargo clippy --workspace --all-targets --locked --offline -- -D warnings` with 0 warnings.

### Known Limitations / Beta Notes
- **Single-Item Chest Pickup (`pickIndex`):** `1747 TreasureBoxPickupReq` retains 0-based `pickIndex` handling with `treasure_box_pickup_single` INFO telemetry; live Unity client edge-case verification for single-item vs. pick-all interactions is ongoing.
- **Live Unity Client Verification:** Automated backend/headless TCP, SQLite, catalog (`CN Nov25`), and contract tests are verified locally; end-to-end live Unity client playtesting for W4.8–W5.0 flows (Day-0 onboarding walkthrough, `菲的新人支援` UI claims, Scene 1 / Riddle chest pickups, banner UI gating, and Issue #4 world item despawn/read-reward flow) remains open and must be confirmed in-game before closing Issue #4 or publishing a release.
- **Unmapped MoonStone Nodes:** MoonStone nodes `(2, 2)` and `(1001, 34)` lack mapped catalog icons and safely return `CfgNotFound` prior to currency debit.
