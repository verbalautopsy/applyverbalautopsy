# Licences of the data

GPL-3 below means version 3 only, as the package InterVA5 states it. AVA's own code is GPL-3.0-or-later. A copy of the whole
program, with these tables, can therefore be passed on under version 3.

| Files | Source | Licence | Authors |
|---|---|---|---|
| `interva5/probbase_v19.csv`, `causetext.csv` | R package InterVA5 1.1.4, `verbal-autopsy-software/InterVA5` @ `d984367` (`probbaseV5_19`, `causetextV5`) | GPL-3 | Zehang Li, Jason Thomas, Peter Byass, Tyler McCormick, Matthew Boyas, Sam Clark. The values are from Peter Byass's InterVA-5 model. Its short texts for the questions (`qdesc`) come with the package; many are worded as WHO's questions are |
| `interva5/probbase_ava.csv`, `probbase_ava_changes.csv` | the same table, adjusted for AVA, and the list of every changed cell | GPL-3, as that table | the same; AVA |
| `check/rules.csv` | the rule columns of the same table, adjusted for AVA | GPL-3, as that table | the same; AVA |
| `conversion/*` | written for AVA from the WHO questionnaires, starting from pyCrossVA's mapping tables (`verbal-autopsy-software/pyCrossVA` @ `63f5afc`, GPL-3.0-or-later) | GPL-3.0-or-later | AVA; ekarpinskiMITRE, pkmitre, owentrigueros, Peter Choi, Yue Chu, Jason Thomas |
| `instruments/fields.csv` | AVA's own compilation of the names, types and answer codes of the columns of verbal autopsy files. It holds no question or answer texts | GPL-3.0-or-later | AVA |
| `instruments/instruments.csv` | written for AVA | GPL-3.0-or-later | AVA |
