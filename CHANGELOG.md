# Changelog

## [0.1.3](https://github.com/scentronix/mahito/compare/v0.1.2...v0.1.3) (2026-12-30)


### Features

* add ma interference and ma clearance ([909576b](https://github.com/scentronix/mahito/commit/909576bfe106b0f97a174411fb87d7e59a6b040d))
* add sweeps along lines and arcs ([1c1a255](https://github.com/scentronix/mahito/commit/1c1a255499cdfaebe8827e2dcfc691768e488dd0))
* compare two steps with `ma diff` ([efc7e58](https://github.com/scentronix/mahito/commit/efc7e58bd5bb9042d7ecb37ae755c7218e5625d0)), refs [#23](https://github.com/scentronix/mahito/issues/23)
* find a session again after a restart of Fusion ([1b5084d](https://github.com/scentronix/mahito/commit/1b5084d99dcade14f0fa000b2dbab64a7dbf85b9))
* import files of the project folder in scripts ([db46c04](https://github.com/scentronix/mahito/commit/db46c042da8d1d67cb6660c5a47a94209520f686)), refs [#24](https://github.com/scentronix/mahito/issues/24)
* install on linux arm64, from a release or with npm ([ff15980](https://github.com/scentronix/mahito/commit/ff15980c5b5bd15f0efbb378b9b226d2f42defc0))
* measure clearance and find overlapping parts in a script ([b2b34c5](https://github.com/scentronix/mahito/commit/b2b34c59574bb6bca8cc2e8d238ef63621716913))
* put the skill in the release archives and the npm package as SKILL.md ([bc7f926](https://github.com/scentronix/mahito/commit/bc7f9263824d34e1a6fc4a1288786bdb1471ab2c))
* ship a skill for agents, which `ma guide skill` prints ([55b8db0](https://github.com/scentronix/mahito/commit/55b8db0ad11e652714ef3d4d2a2c421b9ee441f9))
* show four sides and a scale in one picture ([de13886](https://github.com/scentronix/mahito/commit/de13886b0b066bc4b5b4d23eb69be78e66a3b1ea))
* show one component or body alone in a picture ([5fa77c4](https://github.com/scentronix/mahito/commit/5fa77c45281726afccd82b84ef4dd5e0f893cd55)), refs [#22](https://github.com/scentronix/mahito/issues/22)
* show the toolpaths of a setup or an operation in a picture ([dd6db98](https://github.com/scentronix/mahito/commit/dd6db9804b8f55b5c05c371844840ab55bf7ea20)), refs [#16](https://github.com/scentronix/mahito/issues/16)


### Bug Fixes

* call an edge an arc or an ellipse only if it is one ([31b544e](https://github.com/scentronix/mahito/commit/31b544e988a264efb93a680b6a41c574972ee60c))
* compare every face in push, pull and verify ([4d6aa1b](https://github.com/scentronix/mahito/commit/4d6aa1b0b060b9a56505542bcdbb56f98d9f3373))
* draw large pictures in a fraction of the memory ([fac778d](https://github.com/scentronix/mahito/commit/fac778db6f9b73f92b8ee8464fda3c45063da682)), refs [#11](https://github.com/scentronix/mahito/issues/11)
* keep every hole open in STL and 3MF files and in pictures ([11ba267](https://github.com/scentronix/mahito/commit/11ba2671dc425845e3075555991f9b790be57d2a))
* keep features on a profile whole when another line divides it ([ef0a615](https://github.com/scentronix/mahito/commit/ef0a615324922e2b4bf126bab85f761bc60047eb))
* keep holes open in meshes where they touch each other or the outline ([25a9fd1](https://github.com/scentronix/mahito/commit/25a9fd1998543b97eeea6aa3d003c05524370fef))
* leave no gaps in STL files beside very thin triangles ([5693108](https://github.com/scentronix/mahito/commit/56931088306f6880f0001c55b47820a2bfb891ee))
* let verify take the middle Fusion gives a groove round a bend ([15ee5b1](https://github.com/scentronix/mahito/commit/15ee5b108238bd2f058c1e3f698c05788feb90e9))
* measure bodies in Fusion at its highest accuracy ([0d94286](https://github.com/scentronix/mahito/commit/0d94286fd23e5a4e11c6276d231447c61b5c7e5c))
* name the features that failed in export, measure, preview, undo and redo ([68f3172](https://github.com/scentronix/mahito/commit/68f3172ee96ed4fa83702a4d282e4d4ffe6279ef))
* number names that are taken, as Fusion does ([9bf7a2f](https://github.com/scentronix/mahito/commit/9bf7a2fd21caadf60c5b00e030e5fde747acf753))
* over MCP, pull another design into a document of its own ([4c760d8](https://github.com/scentronix/mahito/commit/4c760d896bac0c54779e60ae6d459f83468fa945))
* push a pattern of one row as one row ([d98d52e](https://github.com/scentronix/mahito/commit/d98d52e6cfce480bc3141598813af6bec4feebe0))
* refuse a document over MCP that is a link to another kind of file ([22eabcc](https://github.com/scentronix/mahito/commit/22eabcc47f5fe1f590bb4181ac870302f5e1a1e7))
* say why a feature cannot be mirrored or patterned, by its name ([a172f8f](https://github.com/scentronix/mahito/commit/a172f8f4cf234e98e3898220c08f6587989c09ab))
* stop a pull that would replace changes in the document ([1b014bb](https://github.com/scentronix/mahito/commit/1b014bbe8b9b02783d0592cbc9a00743ff2bf545))


### Performance Improvements

* hollow out a part with many holes 14 times faster ([f0b1130](https://github.com/scentronix/mahito/commit/f0b1130da14aa07d4f56d4564b44d35b3069e420))
* weld points without a list for every cell ([993faa4](https://github.com/scentronix/mahito/commit/993faa4d5665f9acc3a735cbbb2896291dd0740c))

## [0.1.2](https://github.com/scentronix/mahito/compare/v0.1.1...v0.1.2) (2026-12-30)


### Features

* install on linux, from a release or with npm ([5ab8095](https://github.com/scentronix/mahito/commit/5ab80953b8e599a11f8f33d891a4b37e8cafb856))


### Bug Fixes

* stop when Chrome fails after it began the social preview ([064740f](https://github.com/scentronix/mahito/commit/064740ff12afa7393d40a63ffa1e2b0cb00d2a4d))
* stop when Chrome takes no picture of the social preview ([300bc99](https://github.com/scentronix/mahito/commit/300bc999bbc5d642ebf3b6583a4b7c5925539e33))
* take a relative path to ma for the social preview ([8893bb5](https://github.com/scentronix/mahito/commit/8893bb5c44c914b00526dc5f0191b6acfd3e5404))
