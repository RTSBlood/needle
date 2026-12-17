# Offline data generator

`needle-data` turns OpenStreetMap extracts into the offline street data of the Needle
speedometer: the block files the app downloads, and the list of areas (`index.json`) that tells
it which blocks make up a continent, a country, a region or a district.

It is a command-line program of this workspace and is never part of the app.

## Licence of the data

The code of this directory is under the MIT license, like the rest of the repository. **The
data it produces is not**: it is a database derived from OpenStreetMap, © OpenStreetMap
contributors, made available under the
[Open Database License (ODbL) 1.0](https://opendatacommons.org/licenses/odbl/1-0/).

Whoever publishes that data must keep the attribution. The generator writes it into
`index.json`, [release-notes.md](release-notes.md) carries it on every release, and the app
shows it next to the data.

## What is taken from OpenStreetMap

As little as naming the street under a moving vehicle requires:

- **Ways tagged `highway=*`** that a vehicle or a bicycle travels on: `motorway` to
  `residential`, their `_link` forms, `living_street`, `service`, `pedestrian`, `track`,
  `cycleway`, `busway` and `road`. Footpaths, steps and hiking paths are left out, so that a
  driver is not told the name of the path that runs along the road. Squares drawn as outlines
  (`area=yes`) are left out too.
- **Their name** (`name`). Motorways and other major roads without a name are known by the
  first value of `ref` ("A 6"). Ways with neither are dropped.
- **Their line**, joined end to end where a street was drawn as several ways, simplified to
  within 5 metres and rounded to a hundred-thousandth of a degree (about one metre).
- **Their speed limit** (`maxspeed`) when it is a number, in km/h or mph. It goes to a separate
  file per block, so that the app can do without it.

Nothing else is read: no house numbers, no buildings, no points of interest, no place names.

## How the data is cut

The world is a grid of cells 0.05° wide. A **block** is a square tile of cells; it is as large
as possible while staying under a weight of about one megabyte, so a city is cut into many
small tiles and a desert into few large ones. Each block is two files:

- `<tile>.streets` holds the names and lines,
- `<tile>.limits` holds the speed limits of the same streets.

An **area** is nothing but a list of blocks: those that hold streets of its extract. A block on
a border belongs to both neighbours, and the app downloads it once. An area without an extract
of its own, such as a country made of regions, is the sum of the areas below it.

Blocks are compressed with the reference implementation of zstd. Before a block is written,
it is read back with the app's own reader, which uses another implementation: what the
generator publishes is what the app can read. The same extracts always give the same files,
byte for byte.

## Usage

```sh
cargo build --profile tool --package needle-data
target/tool/needle-data
```

### 1. Describe the areas

A configuration lists the areas and where the extract of each comes from;
[examples/areas.json](examples/areas.json) is a small one.

```json
{
  "areas": [
    { "id": "europe", "name": "Europe", "kind": "continent" },
    { "id": "europe/monaco", "parent": "europe", "name": "Monaco", "kind": "country",
      "names": { "ja": "モナコ" },
      "source": "https://download.geofabrik.de/europe/monaco/monaco-latest.osm.pbf" }
  ]
}
```

- `id` is made of lower-case words, digits and `-`, separated by `/`.
- `kind` is `continent`, `country`, `region` or `district`.
- `name` is the name in the local language; `names` adds other languages by language tag.
- `source` is the address of the area's `.osm.pbf` extract. Give one to the smallest areas
  only: a country whose regions all have a source needs none. Any publisher of extracts will
  do: Geofabrik goes down to regions, and OpenStreetMap France, for instance, publishes one
  extract per French département under `https://download.openstreetmap.fr/extracts/`.

`needle-data geofabrik <index-v1-nogeom.json> <extract id>...` drafts a configuration from
[Geofabrik's index of extracts](https://download.geofabrik.de/index-v1-nogeom.json) for the
extracts named and everything below them. Review it by hand: the levels are guessed from the
depth in the tree, and no translated names are filled in.

### 2. Extract the streets of each area

```sh
needle-data sources areas.json           # one line per area: its id, a tab, its source
needle-data extract areas.json europe/monaco monaco-latest.osm.pbf data-work
```

`extract` reads one extract and files its streets in the work directory. Run it once per area
with a source; an extract can be deleted as soon as it was read. Reading takes about one
gigabyte of memory per gigabyte of extract, so prefer the extracts of regions to those of
whole countries. As a measure, a 126 MB extract with 106 000 streets is read in one second on
a 32-thread desktop computer, with 200 MB of memory.

### 3. Build the data set

```sh
needle-data build areas.json data-work data-out 2026-12-01 --previous index.json
```

The last argument names this version of the data, usually by its date. The output directory
must be empty; it receives:

```text
data-out/index.json                  the list of areas, for the release "data-index"
data-out/releases/<tag>/<tile>.*     the block files to upload, one directory per release
data-out/unchanged/<tag>/<tile>.*    the blocks the previous data set already published
data-out/new-releases.txt            the tags under releases/, one per line
data-out/obsolete-releases.txt       the tags that no block uses any more
```

`--previous` takes the `index.json` published last. A block whose files did not change stays
in the release that already carries it: only what changed is uploaded, and the app, comparing
checksums, only downloads what changed. Without it, everything is new.

`--block-points <number>` changes the weight above which a tile is cut in four; the default,
400 000, gives files of about one megabyte. Smaller blocks follow the borders of small areas
more closely, at the price of more files.

### 4. Check the result

```sh
needle-data locate data-out/releases/<tag> 43.7347 7.4212
```

`locate` prints the streets the app would find within 50 metres of a position, with their
distance and speed limit, using the app's own code.

## Publishing

The app looks for the data in the releases of the repository named in
[`core/src/source.rs`](../core/src/source.rs):

- the release tagged `data-index` carries `index.json`, always under that name;
- each release tagged `data-<data set>-<number>` carries up to 450 blocks, because a release
  holds about a thousand files.

Publish the blocks first and `index.json` last: the app learns about new blocks from the list
only. Releases named in `obsolete-releases.txt` can be deleted, but a phone that still has the
previous list will then be told that the data is unavailable until its user refreshes the
list; leaving them for a while costs nothing.

The workflow [`.github/workflows/data.yml`](../.github/workflows/data.yml) does all of this:
started by hand from the Actions tab, it downloads the extracts of a configuration one at a
time, builds the data set against the list published last, creates the releases and replaces
`index.json`. It never runs on its own.

The list it publishes holds only the areas of the configuration it is given, so it asks for one
each time. The published data comes from [`areas/world.json`](areas/world.json). Read one extract
at a time, the whole world takes longer than the six hours a workflow may run: it was built on a
computer with the same commands, downloading several extracts at once, and the result was uploaded.

A data set name is used once: a second run on the same day needs a name of its own, such as
`2026-12-01.2`.

## Tests

`cargo test --package needle-data` runs the generator on a fictional map written in
OpenStreetMap's file format and reads the result with the app's code: named streets are found
where they are, on both sides of tile borders, with their limits; a street shared by two areas
is stored once; a second data set uploads only what changed.
