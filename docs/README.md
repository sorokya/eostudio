# EO Studio documentation

## Using EO Studio

- [Importing data files](importing.md): bring in an existing server or client
- [File formats](file-formats.md): the files EO Studio reads and writes, and what is in them
- [Your own fields](custom-fields.md): add fields, item types, map layers and new kinds of records
- [Validation](validation.md): the problems EO Studio finds, with their codes
- [Git and the id lock](git.md): working on a project with others

## Formats, for tools and other clients

- [The project format](project.md): the files of a project
- [Record schemas](schema.md): the complete schema reference
- [GUI format](gui/format.md): the exported screens, texts and messages of the client
- [EGF graphics files](egf.md): how graphics are read and written

## How the game works

Taken from the code of the original server and client as rebuilt in
[eo-verity](https://github.com/ExileStudios/eo-verity), with the place of every rule.

- [Fields](fields.md): what every field does in the server and the client
- [Combat and character formulas](combat.md)
- [Drawing maps](rendering/map.md)
- [Drawing characters and NPCs](rendering/actors.md)
- [Drawing items and effects](rendering/effects.md)

## Working on EO Studio

- [Design](../DESIGN.md): how it is built and why
- [Rules for contributors and coding agents](../AGENTS.md)
- [Making a release](release.md)
- [The website](../site/README.md)
- [GUI coverage](gui/coverage.md) and [reference recordings](gui/reference.md): how the built-in client
  screens are checked

## Other projects

| Project | What it is |
|---|---|
| [eo-verity](https://github.com/ExileStudios/eo-verity) | The original server and client, rebuilt |
| [EOSERV](https://eoserv.net) and [etheos](https://github.com/ethanmoffat/etheos) | A server in C++, and a maintained version of it |
| [REOSERV](https://reoserv.net) | A server in Rust, with [documentation](https://reoserv.net/docs) |
| [eo-protocol](https://github.com/Cirras/eo-protocol) | The game's network protocol and pub files |
| [bevel](https://github.com/sorokya/bevel) | The interface toolkit EO Studio is built with |
