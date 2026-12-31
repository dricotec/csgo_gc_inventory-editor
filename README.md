# CS:GO Inventory Editor

Edit your [csgo_gc](https://github.com/mikkokko/csgo_gc) inventory without touching a text file. Add skins, knives, gloves, stickers, agents, cases and more, or copy a whole inventory from Steam.

**[Download the latest version](https://github.com/dricotec/csgo_gc_inventory-editor/releases/latest)** for Windows. It is one `.exe`, with nothing to install.

If you find this project useful, please consider giving it a ⭐

![The inventory page](docs/inventory.png)

## Features

- **Every CS:GO item:** more than 13,000 of them, with CS2 items hidden unless you ask for them.
- **Add many at once:** queue items with their own amount, wear, float and pattern, or paste a list.
- **Import from Steam:** copy any public CS2 inventory, down to the exact float and stickers.
- **Edit many at once:** change or remove a whole selection together.
- **Safe to use:** undo and redo, and a backup of the previous file on every save.

## Guide

- [Getting started](#getting-started)
- [Adding items](#adding-items)
- [Importing from Steam](#importing-from-steam)
- [Editing an item](#editing-an-item)
- [Editing many items](#editing-many-items)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [Problems and answers](#problems-and-answers)

### Getting started

1. Install [csgo_gc](https://github.com/mikkokko/csgo_gc#installation) and start the game once.
2. **Close CS:GO.** The game writes to the same file, so changes made while it runs can get lost.
3. Start `csgo-inventory-editor.exe`.
4. Press **Open** and choose `inventory.txt` in the `csgo_gc` folder inside your game folder. You can also drop the file on the window.
5. Make your changes, press **Save**, and start the game.

The editor opens the same file by itself next time.

### Adding items

![The Add items page](docs/add-items.png)

1. Open **Add items** in the sidebar.
2. Pick a category or search, for example `ak-47 redline`.
3. Click an item to put it in the queue on the right. Click it again for another copy.
4. Set the amount and wear in the queue. The menu on each row also has float, pattern, StatTrak™ count and name tag.
5. Press **Add to inventory**.

To go faster:

- **Shift+click** queues everything between two items.
- **Queue all** queues the whole search result.
- **Wear for every skin** sets the wear of the whole queue.
- **Right-click** an item to add it straight away, or to queue one of every wear.
- **Paste list** takes one item per line:

```
3x AK-47 | Redline (FT)
Karambit | Doppler (Factory New)
Operation Bravo Case x10
```

### Importing from Steam

![Importing a Steam inventory](docs/import.png)

1. Press **Import from Steam** at the top.
2. Paste a profile link, custom name, SteamID or trade link, and press **Look up**.
3. Everything found is selected. Click an item to leave it out.
4. Press **Add**.

Items keep their float, pattern, stickers, StatTrak™ count and name tag. CS2 items are skipped, and CS2 stickers are taken off CS:GO skins, unless you tick **Include CS2 items**. Charms and the contents of storage units cannot be copied.

The inventory has to be public. On Steam that is under **Edit Profile > Privacy Settings > Inventory**.

### Editing an item

Click an item on the **Inventory** page. The panel on the right changes its finish, wear, float, pattern, stickers, name tag, StatTrak™ counter, quality and rarity.

![Choosing a sticker](docs/stickers.png)

### Editing many items

![Several items selected](docs/edit-many.png)

Tick **Select multiple** and click the items you want, or use Ctrl+click, Shift+click and Ctrl+A. The selection stays when you switch category, so you can collect gloves, knives and cases and remove them together.

### Keyboard shortcuts

| Keys | Action |
| --- | --- |
| Ctrl+O | Open |
| Ctrl+S, Ctrl+Shift+S | Save, save as |
| Ctrl+Z, Ctrl+Y | Undo, redo |
| Ctrl+D | Duplicate the selection |
| Delete | Remove the selection |
| Ctrl+A | Select everything shown |
| Ctrl+F | Search |
| Ctrl+1, Ctrl+2, Ctrl+3 | Inventory, Add items, Contributors |

### Problems and answers

**Windows says it protected my PC.** The exe is not signed. Press **More info**, then **Run anyway**, or [build it yourself](#building).

**My changes are gone in the game.** CS:GO was probably running while you saved. Close it, open the file again and redo the change.

**I want my old inventory back.** The version before the last save is next to the file, as `inventory.txt.bak`. Rename it to `inventory.txt`.

**An item is missing from Add items.** It may have come with CS2. Tick **CS2 items** to see those, but they may not work in CS:GO.

**The import says there were too many requests.** Steam limits how often inventories can be read. Wait a few minutes.

**The text is too small or too big.** Change **Size** at the bottom of the sidebar. Animations can be turned off in the settings menu.

## Building

Install [Rust](https://rustup.rs), then run:

```
cargo build --release
```

The exe is in `target/release`. GitHub Actions also builds every push, and a tag such as `v2.0.0` publishes a release.

What counts as a CS:GO item is listed in `assets/csgo_items.txt`, taken from the last `items_game.txt` of the game.

## Contributing

1. Fork the repository and create a branch.
2. Make your change, and check it with `cargo test` and `cargo clippy`.
3. Open a pull request.

Everyone who contributes shows up on the **Contributors** page of the editor.

## Credits

- Made by [drico](https://github.com/dricotec)
- [csgo_gc](https://github.com/mikkokko/csgo_gc) by Mikko Kokko
- Item names and pictures from [CSGO-API](https://github.com/ByMykel/CSGO-API) by ByMykel

See [LICENSE.md](LICENSE.md) for the license.
