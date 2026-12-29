# Work of others in Windowsill

The app is MIT licensed, see [LICENSE](LICENSE). It contains work of others under licences of their own.

The windows are made with [Slint](https://slint.dev), under its Royalty-free License 2.0. In a release, all of
this is in the `LICENSE` file, together with the notices of the Rust libraries inside the programs.
`node tools/notices.mjs` prints that part.

Slint's logo (`ui/slint-logo-small-*.svg`) is by SixtyFPS GmbH, under the
[Creative Commons Attribution-NoDerivatives 4.0](https://creativecommons.org/licenses/by-nd/4.0/legalcode) license.

## Apache License 2.0

The text is in [assets/mdi-license.txt](assets/mdi-license.txt).

- The wake word model "Okay Nabu" (`assets/okay_nabu.tflite`) and the recording for the test
  (`tests/data/okay_nabu.wav`): [microWakeWord](https://github.com/kahrendt/microWakeWord) by Kevin Ahrendt, taken
  unchanged from [pymicro-wakeword](https://github.com/OHF-Voice/pymicro-wakeword) 2.5.0.
- `src/core/wake/features.rs` follows the "microfrontend" of
  [TensorFlow](https://github.com/tensorflow/tensorflow), Copyright The TensorFlow Authors, rewritten in Rust.
- Icons: [Material Design Icons](https://pictogrammers.com/library/mdi/) by Pictogrammers.


## KISS FFT (BSD 3-Clause)

The fixed-point FFT in `src/core/wake/features.rs` follows [KISS FFT](https://github.com/mborgerding/kissfft).

```text
Copyright (c) 2003-2010, Mark Borgerding
All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice,
   this list of conditions and the following disclaimer.
2. Redistributions in binary form must reproduce the above copyright notice,
   this list of conditions and the following disclaimer in the documentation
   and/or other materials provided with the distribution.
3. Neither the author nor contributors' names may be used to endorse or
   promote products derived from this software without prior written
   permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES ARE DISCLAIMED. IN NO EVENT SHALL THE
COPYRIGHT OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE.

```
