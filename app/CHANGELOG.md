# Changes in the AVA desktop program

## 0.0.6 (2026-12-27)

Corrections after a full check of 0.0.5. The methods and the tables are the same, and so are the results, except for files of the first kind below.

- A question with several choices that was exported as one column for each choice, with the ticks written "1.0" and "0.0", was read as if nobody
  had answered it. AVA now reads such columns like any other yes or no, and lists the values it cannot read. Files that also have the question in one
  column were not affected.
- With InSilicoVA, AVA says when a grade's probability was set halfway between its neighbours. For the lowest grade this happens in most files of
  several hundred deaths, whatever the answers. AVA now says so in the log, and keeps the message on the Results page for the grades that the answers led to.
- Every download has `NOTICE.txt`, with the authors of the work that AVA builds on and the licences.
- The program, the guide and the pages say "VA data" or "record" where they said "interview".
- The comparison with known causes says where AVA's gain comes from: deaths from injury, and one rule of the data check.
- `--version` and `--help` work from a terminal.

## 0.0.5 (2026-12-27)

Replaces 0.0.4. The methods, the tables and the results are the same.

- The texts about the comparison with the R versions now cover two collections of deaths, in the guide and in "How AVA works".

## 0.0.4 (2026-12-26)

The first version of the program. Versions 0.0.1 to 0.0.3 were AVA's packages, which share its version numbers.

- Reads WHO 2016 and WHO 2012 data, and files already converted to InterVA5's indicators, from CSV, text or Excel.
- Recognises the questionnaire, reports problems in the file, and lets the user correct them.
- Converts and checks the answers.
- Runs InterVA5 and InSilicoVA, with adjustments to some tables, rules and steps. Three items for consideration in the
  published methods are kept as they are, so that the results can be compared with them, and AVA says when one of them applies.
- Shows and saves the causes for all deaths and by age and sex, each death's causes, and the user's own file with notes
  and causes. The CSMFs are shown for both sexes together, for women and girls, and for men and boys.
- Compares InterVA5's and InSilicoVA's results on the same deaths, in a table and a plot.
- Gives a 95% interval with InSilicoVA's CSMFs, and with each death's probabilities.
- A guide with every control, four worked examples, and a description of the algorithms.
