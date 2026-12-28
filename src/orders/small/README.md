# The tiny model that knows what people mean

`model.bin` (23 MB) reads a sentence such as "make the letters fat" together with the name of each control on the screen, and says how
well they fit. The engine presses the best one if the model is sure and the press does no harm. It runs inside the engine, on this
computer, in some hundredths of a second, and takes less than 80 MB of memory while somebody talks to Eyeline. Five minutes after the last
sentence it is forgotten again.

It began as [all-MiniLM-L6-v2](https://huggingface.co/sentence-transformers/all-MiniLM-L6-v2) by the makers of Sentence Transformers,
based on MiniLM by Microsoft, licence Apache 2.0 (see `LICENSE`). Changed for Eyeline: it was taught anew with invented screens and
sentences, compares the two texts in a last step of its own, and has one byte for each number instead of four.

It learned from about 40,000 sentences for 1,050 screens. Almost a third of them ask for nothing that a press can do. They were written by
Claude, and all names in them are invented. For 30 screens that it had never seen, it carried out 124 of 135 plain orders and 43 of 120
loosely worded ones by itself, and pressed something else 4 times. The rest goes to the AI.

What somebody calls by its name is pressed in the first short pause and not only when the sentence is over, if the model is sure to 97 %,
nothing else on the screen has these words in its name, and the press only opens or shows something. That was so for 30 of those 135 plain
orders, and each of the 30 was the right one.

## The reader

`reader.bin` (11 MB) cuts a spoken order into its steps. In "okay so can you open Slack and write see you at ten in the box, please" it
marks what is only talk, where a step begins, which words are to be typed, and what takes thought. The engine carries out the first step,
looks at the screen again, and goes on with the next one, so a whole order needs no AI. Only questions and what takes thought are left to
it, and so is everything that sends, buys or deletes.

It takes the meanings of the words from `model.bin` and has six layers of its own, which are unpacked one after the other, so that it adds
little to the memory. It takes some thousandths of a second for a sentence.

It learned from 4,400 orders that Claude wrote as people speak, and from many more that were put together from those, from the sentences of
the model above, and from names of apps and sites. All names of people in them are invented.
