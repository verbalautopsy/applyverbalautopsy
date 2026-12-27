<!-- Made by make.py from ava-algorithms.qmd, d2da5bfa7fd2: change that, not this. -->

# How AVA works
Samuel J. Clark
2026-12-27

AVA reads verbal autopsy (VA) data collected with the WHO 2016 questionnaire ([Nichols et al. 2018](#ref-nichols2018)) or the WHO 2012 questionnaire ([<span class="nocase">Leitao et al.</span> 2013](#ref-leitao2013)), and files already converted to the methods’ own yes/no indicators. It estimates causes of death with two published methods: InterVA5 ([Byass et al. 2019](#ref-byass2019)) and InSilicoVA ([McCormick et al. 2016](#ref-mccormick2016)). This page states what it computes, and what the existing software computes in the same place. With the tables that come with AVA’s source code ([Table 2](#tbl-tables)), you can work out the same results, for InSilicoVA up to the chance in its random numbers. The words **AVA differs** mark each place where AVA does something else.

AVA builds on the following work, and would not exist without it.

- The WHO verbal autopsy questionnaires are the work of the World Health Organization and its partners ([Nichols et al. 2018](#ref-nichols2018)). They gave verbal autopsy an international standard that automated methods can analyse.
- InterVA is the work of Peter Byass and colleagues ([Byass et al. 2012](#ref-byass2012), [2019](#ref-byass2019)): the model, the probbase, built from expert judgement and data, and the rules of the data check, freely available and used around the world.
- InSilicoVA is the work of Tyler McCormick, Zehang Richard Li, Clara Calvert, Amelia Crampin, Kathleen Kahn and Samuel Clark ([McCormick et al. 2016](#ref-mccormick2016)): a probabilistic model of all the deaths together, which gives probabilities for each death and CSMFs with their uncertainty.
- The openVA software ([Li et al. 2023](#ref-li2023)) is the work of the openVA Team, with Zehang Richard Li as lead maintainer. It put these methods into open, documented packages that anyone can use, read and check, which made this page possible. The R packages InterVA5 (authors: Zehang Li, Jason Thomas, Peter Byass, Tyler McCormick, Matthew Boyas and Sam Clark) and InSilicoVA (Zehang Richard Li, Tyler McCormick and Sam Clark); the Python packages behind pyOpenVA (Jason Thomas and Sherry Zhao); and pyCrossVA (ekarpinskiMITRE, pkmitre, owentrigueros, Peter Choi, Yue Chu and Jason Thomas), each as the package’s own description names them.

On this page, “the existing software” is that software as we read it in its source code:

- in R, the packages InterVA5 1.1.4 (the version on GitHub) and InSilicoVA 1.4.2 (whose sampler is written in Java);
- the desktop program pyOpenVA, which converts files with pyCrossVA 1.01 and runs Python versions of the same two methods. Where we speak of it and not of R, we say pyOpenVA.

Each section gives the method and what AVA does, then what the existing software does, then where AVA does something else and why. We could make many of these choices only because the existing software was there to learn from. Boxes numbered with an E, such as Algorithm 3E, describe the existing software. The effect of a difference on the results is given where we have measured it.

Every run follows the same path:

```math
\text{data file}
\;\xrightarrow{\text{identify}}\; \text{known questionnaire}
\;\xrightarrow{\text{convert}}\; \text{353 yes/no indicators}
\;\xrightarrow{\text{check}}\; \text{consistent answers}
\;\xrightarrow[\text{or InSilicoVA}]{\text{InterVA5}}\; \text{causes of death}
```

The causes are given for each death and for the population.

<a id="sec-notation"></a>

## 1. Notation

| Symbol | Meaning |
|----|----|
| $`i = 1,\dots,n`$ | deaths |
| $`j = 1,\dots,J`$ | indicators, $`J = 353`$ |
| $`c = 1,\dots,C`$ | causes of death, $`C = 61`$, of which 11 are external causes (injuries) |
| $`x_{ij} \in \{1, 0, \varnothing\}`$ | answer: yes, no, missing |
| $`s_{ij} \in \{1, 0, \varnothing\}`$ | the same answer as *evidence*: 1 if it is the answer the probbase grades |
| $`g_{jc}`$, $`q_{jc}`$ | the probbase’s grade for indicator $`j`$ and cause $`c`$, and its value |
| $`p_c`$ | the probbase’s prior probability of cause $`c`$, before any answer is known |
| $`\pi_c`$ | the cause-specific mortality fraction (CSMF) of cause $`c`$: the fraction of the deaths that it caused |

$`\mathbf 1[\cdot]`$ is 1 if what is in the brackets is true, and 0 if not. $`\#`$ counts, $`\lfloor\cdot\rfloor`$ rounds down, and $`\leftarrow`$ means “becomes”.

The **probbase** is InterVA5’s table, version 19, of how likely each indicator is among deaths from each cause. Most of it is expert judgement. For 89 indicators that the WHO 2012 questionnaire did not have, its authors set the values mainly from a random half of a large collection of hospital deaths with known causes ([Byass et al. 2019](#ref-byass2019)). Both methods use the probbase. Its 15 grades have these values:

<div id="tbl-grades">

Table 1: The grades and their values

| I   | A+  | A   | A−  | B+  | B    | B−   | C+   | C     | C−    | D+    | D      | D−     | E       | N   |
|-----|-----|-----|-----|-----|------|------|------|-------|-------|-------|--------|--------|---------|-----|
| 1   | 0.8 | 0.5 | 0.2 | 0.1 | 0.05 | 0.02 | 0.01 | 0.005 | 0.002 | 0.001 | 0.0005 | 0.0001 | 0.00001 | 0   |

</div>

For 22 indicators the graded answer is “no” (for example, “did the baby ever cry?”). For those, $`s_{ij} = 1 - x_{ij}`$. For all others, $`s_{ij} = x_{ij}`$. Missing stays missing.

**AVA differs:** it uses a revised probbase. Of its cells, 38 are changed, in two indicators:

- One cell was blank: the grade of convulsions (`i220o`) for the circumstance “culture”. It is N, as InterVA5 reads it.
- “Complications in the last 3 months of the pregnancy” (`i368o`) was N for every cause that an infant of 1 to 11 months can have, except one. A “yes” then ruled out nearly everything. For these 37 causes the grade is now E, the smallest above N.

No other expert grade is changed. Some rules of the data check are revised too ([Section 4.3](#sec-rule-limits)).

One question, on heavy bleeding after a delivery or an abortion (`i329o`), is graded as if it were about deliveries only, and AVA keeps those grades as published. A “yes” rules out abortion and ectopic pregnancy as the cause in InterVA5, and all but rules them out in InSilicoVA. One of InterVA5’s own rules sets the answer aside if the woman did not die during labour or delivery (`i312o` “no”), and AVA does the same where an abortion is recorded, as it does for three more questions about a delivery (`i328o`, `i331o` and `i332a`). AVA marks every other death whose VA data record an abortion with such bleeding.

The rest of what a program needs is in tables, each a plain text file:

<div id="tbl-tables">

Table 2: The tables AVA is built with

| File in AVA’s source code | What it holds |
|:---|:---|
| `data/interva5/probbase_ava.csv` | The probbase: the grades, the answer that is graded and, in the first row, the priors |
| `data/interva5/probbase_ava_changes.csv` | The 38 changed cells, with the old and the new grade, and a number for the reason: `DR-010` for the blank cell, `DR-042` for the other 37 (both reasons are above) |
| `data/check/rules.csv` | The rules of the data check, and whether the WHO 2016 questionnaire supports each |
| `data/conversion/rules.csv`, `codes.csv` | The rule for each indicator and questionnaire; the numbers that stand for “don’t know” and “refused” |
| `data/instruments/fields.csv` | The questions of each questionnaire and their valid answers |

</div>

<a id="sec-identify"></a>

## 2. Identification: what is this file?

Before anything else, AVA works out which questionnaire produced the file and whether the file is sound. It compares the file with a description of each questionnaire version $`v`$ it knows: the fields $`F_v`$, and the valid answers to each. Let $`K`$ be the file’s columns that hold a field of any questionnaire. Capitals, and the names of groups that some programs put before a column’s name, do not matter. Let $`U_v \subset F_v`$ be the fields AVA uses. Three proportions measure the match:

<a id="eq-identify"></a>

```math
R_v = \frac{|K \cap F_v|}{|K \cup F_v|} \;\text{(fit)},
\qquad
S_v = \frac{|K \cap U_v|}{|U_v|} \;\text{(used fields found)},
\qquad
V_v = \frac{\#\{\text{valid answers in } K \cap F_v\}}
{\#\{\text{answers in } K \cap F_v\}} \;\text{(answers that are valid)}.
\tag{1}
```

An answer is valid if it is one of the question’s own or a usual way to write one, or, where an amount is asked for, a number, “don’t know” or “refused”. Questions without a list of answers, such as names, are not counted in $`V_v`$.

A length of time that the form saves both in parts and as one number counts in $`S_v`$ if the file has either.

The questionnaire is the one with the largest $`R_v`$. Its version is the one that the columns speak least against. A column that a version does not have counts 5 against it. A column that it has, and the file does not, counts $`-\ln(1-p)`$, at most 5, where $`p`$ is the proportion of similar columns that the file has: little in a file from which many columns were taken out. Columns that belong to the same versions and are all absent count 5 at most together. Versions within 4.6 of the best (odds of 100 to 1) stay possible, and the values of five lengths of time decide between them if they can: 0.67 is a number of months, and 90 is a number of days.

The file is *identified* if $`S_v \ge 0.8`$, $`V_v \ge 0.9`$ and no other questionnaire comes close: within 0.15 in $`R`$, and with fewer than 10 more of the file’s columns foreign to it. It is *not identified* if $`S_v < 0.2`$, and *probably* that questionnaire in between. For a questionnaire that AVA recognises but does not analyse, 50 of its fields are enough, whatever $`S_v`$ is.

<div id="box-identify" class="algorithm">

**Algorithm 1.** Identify the file and decide with the user

read the file: its encoding, separator, header row, and any repeated or empty columns\
compute $`R_v`$, $`S_v`$ and $`V_v`$ for every known version; choose the questionnaire, then the version\
look for problems of structure:\
    no usable column for sex, age, ID or consent; repeated IDs or rows; records with no answers\
    columns that are empty, hold one value throughout, or hold another column’s values\
    answers that are labels or translations instead of codes; more than one version in one file\
verdict: *identified*, *probably*, or *not identified*, with the evidence for it\
**show the user** what was found, good and bad\
**if** *identified* with no serious problem **then** the user continues\
**else** the user chooses:\
    correct it here (name the questionnaire, match columns, match answers, choose the ID), then start again\
    correct the file outside AVA, then start again\
    continue anyway, unless no method could use the file; the problems accepted are then stated with every result

</div>

Versions that share every field and answer cannot be told apart, and need not be: AVA names them together, as 1.5 and 1.5.1 usually are. Where several versions remain possible, AVA converts the file as each of them. If any indicator differs, it asks the user which version it is, before going on; if none does, it does not matter. The file itself is never changed. Corrections are kept separately and saved with the results.

The same report is made after conversion and after the data check: what was done, how many answers it touched, and whether anything is seriously wrong. The user can stop at each point. The methods run only after the last one.

No method could use a file from a questionnaire AVA does not analyse, or one with no VA data, no consent, no death with both a sex and an age, or answers that are not in line with their questions. AVA recognises some questionnaires that it does not analyse, such as WHO 2022, and says so.

The cut-offs were set on made-up files, altered in known ways, and then checked on 966 others altered in the same ways. In none of those did AVA name the wrong questionnaire as *identified*.

**AVA differs:** this step is new. pyOpenVA works with the WHO 2016 questionnaire, and converts every file as a WHO 2016 file (version 1.5.1). A column it expects and does not find gives a warning, and counts as empty.

<a id="sec-convert"></a>

## 3. Conversion: from questionnaire to indicators

Each of the 353 indicators has one rule for each questionnaire version. A rule is made of tests joined by *and* and *or*. A test asks whether an answer is one of the choices named, whether an amount is within limits, or the age at death is within limits. For example, “cough for less than 3 weeks” is *days* $`+`$ *months* $`< 21`$ days.

Every test has one of four values: **true**, **false**, **unknown** (asked, but not known) and **blank** (not answered). *And* is false if one part is false, *or* is true if one part is true. Otherwise the result is known only if every part is; if not, it is unknown if any part is unknown, and blank if none is.

<div id="box-convert" class="algorithm">

**Algorithm 2.** Convert the VA data of one death (only if consent was given)

**read each answer**: a choice however it is written; a number; or unknown, which includes\
    the numbers the questionnaire keeps for “don’t know” and “refused” (99, 88 or 999, by version and question)\
    and anything that is not an answer to the question, which is counted and reported\
**work out one age:** from the dates; else as the respondent gave it; else from the age group\
**for** each indicator $`j`$\
    $`r \leftarrow`$ $`j`$’s rule or, if that is blank and there is a second way to ask, the rule for the second way;\
         if the first is unknown, the second is not tried\
    $`x_j \leftarrow 1`$ **if** $`r`$ is true, $`0`$ **if** $`r`$ is false, $`\varnothing`$ **otherwise**

</div>

**How the rules are written.** In the table, `|` stands between choices that count alike, and `;` between the ways to ask. After `yes if` a rule can only give “yes”, and after `no if` only “no”, when what follows is true. In every other case it gives missing. An empty rule means that the questionnaire has no such question.

**Answers.** Capitals, spaces and underscores do not matter. Where the answer is a choice, “Y”, “1” and “true” are read as yes, and “n”, “0” and “false” as no; “9”, “99”, “unknown” and the usual ways to write “don’t know” are read as that. A “2” is not guessed: AVA asks. A cell is blank if it is empty or holds “NA”, “NaN”, “N/A”, “null”, “none”, “-” or “.”. These count as unknown:

- an amount below zero;
- the sex “undetermined”;
- 999 for the time of the baby’s first cry (`Id10106`, version 1.4.1), which means “never”.

If “don’t know” stands beside another answer in the same cell, or beside another part of the same amount, it is set aside and the other counts.

**Amounts.** A length of time given in parts $`p_1, p_2, \ldots`$ with units $`u_1, u_2, \ldots`$ is one amount, $`d = \sum_i p_i u_i`$ over the parts given, compared once. A year is 365.25 days and a month a twelfth of a year. Bands do not overlap: “one week, but less than two” is $`7 \le d < 14`$ days.

**The age** is the first that the VA data have, in this order:

- WHO 2016: the days between the dates; the age given for the stated age group (newborn, child or adult); any other age given, in the form’s own years or months too; and last the age group itself: under 28 days, 28 days to 11 years, or 12 years and over.
- WHO 2012: the years, the months or the days, whichever is the first above zero. If none is, 0 days is an age, and else 0 months or 0 years.

In WHO 2016 a zero is an age only if the age group is newborn or not stated. An age over 130 years is not used. If the form gives both days and completed years, the years stand when the days agree with them to within 40 days.

An age in whole years or months lasts until the next one is complete, and one known only as an age group covers the whole group. A test of the age is true or false only if it is so for all of that time. Otherwise it is unknown: an “adult” with no age given may or may not have been 50 or older.

Each record keeps the ID it has in the file. If an ID is blank or repeated, the row number is added.

<a id="what-the-existing-software-does"></a>

### 3.1 What the existing software does

pyCrossVA made conversion open: one readable table for each pair of questionnaire and method, which anyone can inspect and revise. AVA’s rules were written with those tables at hand. The table from WHO 2016 (version 1.5.1) to InterVA5 has 390 rows for the 353 indicators. A row names an indicator $`j`$, one column of the file, and one comparison of that column with a value (equal, greater, less, between). In 30 rows, for 24 indicators, it also names a prerequisite: another indicator $`h`$. For 20 of the 24, $`h`$ is the screening question of a follow-up. For the other 4, such as “a woman aged 12 to 19”, $`h`$ is “female”.

<div id="box-convert-existing" class="algorithm">

**Algorithm 2E.** The existing conversion (pyCrossVA 1.01, `transform`)

find each column by the question’s ID at the end of its name; a column that is not found is empty\
read as empty: a cell with nothing in it, and “dk”, “DK”, “ref” and “Ref”\
every indicator starts as missing\
**for** each row of the table, first those without a prerequisite, then the others:\
    $`t \leftarrow \varnothing`$ **if** the cell is empty, or numbers are compared and the cell is not a number\
    **else** $`t \leftarrow 1`$ **if** the comparison holds, $`0`$ **if** it does not; text must match exactly\
    **if** $`x_h = 0`$ **then** $`t \leftarrow 0`$, **else if** $`x_h = \varnothing`$ and $`t = 1`$ **then** $`t \leftarrow \varnothing`$\
    $`x_j \leftarrow 1`$ **if** $`x_j = 1`$ or $`t = 1`$; **else** $`0`$ **if** $`x_j = 0`$ or $`t = 0`$; **else** $`\varnothing`$

</div>

So an indicator is “yes” if any of its rows holds, “no” if at least one row could be judged and none holds, and missing if no row could be judged. “Between” includes both ends. Each row looks at one column, and two columns are combined through a prerequisite. pyOpenVA asks pyCrossVA to ignore capitals in column names; the answers are compared as they are written.

<a id="where-ava-differs-and-why"></a>

### 3.2 Where AVA differs, and why

**AVA differs** from the existing conversion in four ways. Each is meant to keep the indicators close to what the respondent said:

- A follow-up that was not asked is missing, not “no”. In the existing conversion a “no” prerequisite makes its row “no”: after “no cough”, both “cough for less than 3 weeks” and “cough for 3 weeks or more” are “no”. This concerns the 20 follow-ups. InSilicoVA counts each “no” as evidence. (Where the prerequisite is “female”, “no” is right for a man, and AVA gives it too.) In AVA “don’t know”, “refused” and answers the question does not have are missing too. In the existing conversion an answer that is not one of the question’s choices, such as a cell that holds one space, matches no comparison and so gives “no”, and 99 and 88 are compared as amounts. This works as meant for files that are already clean.
- Capitals and spaces do not matter, and each of several answers in one cell counts. The existing conversion compares the whole cell exactly: “Yes” is not “yes”, and “stridor grunting” is neither stridor nor grunting.
- An illness has one length and a death one age. The existing conversion judges each part in its own row: a stiff neck for “1 month and 2 days” is both “less than one week” and “at least one week”. Two columns for age can give two age groups.
- Limits, units and choices are the questionnaire’s own. AVA’s rules were written from the questionnaires, and where the table and the questionnaire differ on these, AVA follows the questionnaire. For example, some of the table’s bands meet at their ends: a fever of 14 days is both “at least one week, but less than 2 weeks” and “at least 2 weeks”. For WHO 2012, questions asked in the negative are read as such.

<a id="sec-check"></a>

## 4. Data check

VA data can hold answers that cannot all be true, or answers to questions that do not apply. The probbase carries rules about this, in columns beside the grades: for each indicator up to eight of the first kind, and one of each of the others. There are three kinds:

- **don’t ask** $`(j, k, v)`$: question $`j`$ does not apply if question $`k`$ has the answer $`x_k = v`$;
- **ask only if** $`(j, k, v)`$: follow-up $`j`$ applies only if its screening question $`k`$ has the answer $`x_k = v`$;
- **newborns only** $`(j)`$: question $`j`$ applies only to deaths under 28 days.

AVA’s check marks questions as *not applicable*, then sets their answers to missing. A rule about age may name several age groups in the place of $`k`$.

<div id="box-check" class="algorithm">

**Algorithm 3.** Check the VA data of one death

**if** consent was asked for and not given **then** leave the record out, and list it\
$`Z \leftarrow \varnothing`$, the set of questions that do not apply\
**1. Who the person was.** Add to $`Z`$:\
    every question whose *don’t ask*, *ask only if* or *newborns only* rule fails for the recorded sex and age\
    every sex or age indicator that disagrees with the recorded sex and age\
**2. Follow-ups,** screening questions first. For each rule *ask only if* $`(j, k, v)`$ that the questionnaire supports at this\
    person’s age, add $`j`$ to $`Z`$ if either\
    $`x_k = 1 - v`$, and $`k`$ was not in $`Z`$ when this step began; or\
    $`k`$ is in $`Z`$ now, put there by a rule the questionnaire supports at this person’s age\
**3. Answers that rule out others,** all at once, using only answers not in $`Z`$ when this step began:\
    for each rule *don’t ask* $`(j, k, v)`$, **if** $`x_k = v`$ **then** add $`j`$ to $`Z`$\
    **if** the answers record an abortion (`i334o` or `i336o` “yes”) and she did not die during labour or delivery (`i312o`\
         “no”, as it was given) **then** add `i328o`, `i329o`, `i331o` and `i332a`, four questions about a delivery, to $`Z`$\
**4. Follow-ups again:** as step 2, but with the answers as they were when step 3 began\
**for** each $`j \in Z`$ with an answer: $`x_j \leftarrow \varnothing`$, and record the rule responsible

</div>

The recorded sex and age are the two indicators of sex and the seven age groups `i022a` to `i022g`. The finer bands, `i022h` to `i022n`, act in rules as ordinary answers do. If sex or age is unknown or given twice, no rule about it applies, and the death is left out and listed. A missing screening question says nothing, so its follow-up is kept. If two answers rule each other out, both become missing. Step 2 looks at whether the questionnaire supports a rule for two reasons. Where the questionnaire asks both questions separately, “no” to the one and “yes” to the other can both be true, so both stand. And when only a rule of InterVA5’s own sets a screening question aside, the question may well have been asked, and its follow-up can stand. The table’s column `backed_by_who_2016` says at which ages the questionnaire supports a rule: `all`, `none`, or some of the groups `a` (65 and over), `b` (50 to 64), `c` (15 to 49), `d-` and `d+` (5 to 11 and 12 to 14), `e` (1 to 4), `f` (28 days to 11 months) and `g` (under 28 days). A person of 5 to 14 needs both `d-` and `d+`. If the age is unknown, only `all` counts.

<a id="what-the-existing-software-does-1"></a>

### 4.1 What the existing software does

The rules are InterVA5’s, published with the probbase. Both methods apply them with one compact function, `DataCheck5` of InterVA5 1.1.4. It works on one death at a time, and changes the answers as it goes.

<div id="box-check-existing" class="algorithm">

**Algorithm 3E.** The existing check of the VA data of one death (`DataCheck5`)

**repeat twice:**\
    **for** each indicator $`j`$, in the order of the probbase, **if** $`x_j`$ is not missing:\
        **for** each of its rules *don’t ask* $`(j, k, v)`$, in turn:\
            **if** $`s_j = 1`$ and $`x_k = v`$ **then** $`x_j \leftarrow \varnothing`$, and go to the next indicator\
        for its rule *ask only if* $`(j, k, v)`$, **if** $`s_j = 1`$:\
            **if** $`x_k = \varnothing`$, or $`x_k = 1 - v`$ and $`v`$ is the answer that is graded for $`j`$, **then** $`x_k \leftarrow v`$\
        for its rule *newborns only* $`(j)`$:\
            **if** $`s_j = 1`$ and the newborn indicator is not “yes” **then** $`x_j \leftarrow \varnothing`$

</div>

Three things follow from this:

- A rule acts on the answers as the earlier rules left them. The result therefore depends on the order of the table, and the second pass can change what the first made.
- The *ask only if* rule writes the screening answer. It fills in a missing one. It also replaces one that contradicts the follow-up, when $`v`$ is the answer graded for $`j`$: in the usual case, a “no” becomes “yes” because a follow-up said “yes”. The rule appears to be designed to complete the data, so that the answers agree.
- Sex and age enter as indicators that *don’t ask* rules refer to. There is no separate step for who the person was.

For InterVA5 a graded answer is removed ($`s_j = 1`$), since no other answer is used. For InSilicoVA the same function is called with one change: a *don’t ask* rule removes the answer whatever it is, because a “no” counts there. A list of what was changed is made when a log file is asked for.

<a id="where-ava-differs-and-why-1"></a>

### 4.2 Where AVA differs, and why

**AVA differs:**

- No rule makes an answer. AVA takes as evidence what the respondent answered, so it removes answers and writes none. Where a follow-up contradicts its screening question, the follow-up goes (step 2).
- The order of the rules does not matter, and checking twice changes nothing. The steps of Algorithm 3 each apply their rules to one fixed set of answers.
- The recorded sex and age come first (step 1), so a question that could not be asked of this person is gone before any answer to it can act on another.
- Every removed answer is listed, with the rule and whether the questionnaire supports it.

Most of the difference between AVA’s results and the existing software’s comes from this stage ([Section 7](#sec-sizes)).

<a id="sec-rule-limits"></a>

### 4.3 Known limits of the rules themselves

InterVA5’s published rule set has 1,317 rules. AVA 0.0.6 takes it over with these changes, which make 1,316:

- Six rules are left out. Five remove a question about the delivery, such as “died after delivering a baby”, if the woman did not die during labour or delivery. The sixth asks about heavy bleeding after a delivery (`i329o`) only if there was also bleeding in pregnancy (`i325o`).
- Four rules of the same kind, about `i328o`, `i329o`, `i331o` and `i332a`, are used only where an abortion is recorded (step 3).
- “Died within 6 weeks of an abortion” (`i336o`) now follows “a pregnancy that ended in an abortion” (`i334o`), not “died during an abortion” (`i335o`).
- Five are added. “A woman aged 12 to 19” applies only at ages 5 to 49. “Neither pregnant nor recently pregnant” (`i310o`) does not apply after a “yes” to any of three questions about a pregnancy (`i305o`, `i306o`, `i309o`), nor `i309o` after a “yes” to `i310o`.

We compared each rule with the logic of the WHO 2016 questionnaire. The questionnaire itself supports 983 of the 1,316 at every age. Two more follow from the words of a question: suicide and violence by another person (`i099o`, `i100o`) after “no” to “was (s)he subject to violence (suicide, homicide, abuse)?”.

Fifty *ask only if* rules concern questions that the questionnaire asks separately. AVA does not use these. For example, a “yes” to “pregnant for less than 6 months” (`i309o`) stands beside a “no” to “pregnant at death” (`i305o`), because the questionnaire also asks it of women whose pregnancy had recently ended. The existing check keeps the “yes” too, and changes the “no”.

The other rules are kept, because they are part of the published method, but they can remove answers the questionnaire allows:

<div id="tbl-rule-limits">

Table 3: Rules kept in 0.0.6 that the questionnaire does not fully support

| Rules | How they differ from the questionnaire | Example |
|---:|:---|:---|
| 233 | InterVA5’s own: the questionnaire can ask the question in a case where the rule removes it | “Did the baby ever breathe?” is removed for a baby who lived more than two days. Four of these are used only after an abortion |
| 25 | Agree with the questionnaire at some ages, not at all | “Did she ever have a period?” is removed for all girls aged 5 to 14, though the questionnaire asks it from age 12 |
| 23 | Treat two choices of one question as exclusive when both can be true | A rash on the face *and* on the trunk |

</div>

<a id="sec-interva"></a>

## 5. InterVA5

InterVA5 applies Bayes’ theorem to each death on its own. Only the graded answers count: an indicator with $`s_{ij} = 0`$ or missing says nothing.

<a id="model"></a>

### 5.1 Model

The probbase has 70 columns in three groups, each handled separately: 3 pregnancy states ($`A`$), 61 causes ($`B`$) and 6 circumstances of death ($`D`$). With prior $`p_c`$ for column $`c`$ in group $`G`$,

<a id="eq-interva"></a>

```math
P_{ic} \;=\; \frac{p_c \displaystyle\prod_{j:\, s_{ij}=1} q_{jc}}
{\displaystyle\sum_{c' \in G} p_{c'} \prod_{j:\, s_{ij}=1} q_{jc'}} ,
\qquad c \in G .
\tag{2}
```

This is the calculation the method’s authors describe ([Byass et al. 2012](#ref-byass2012), [2019](#ref-byass2019)), and AVA takes it over whole, with its thresholds: 0.4 and half of the first cause for the causes ([Byass et al. 2012](#ref-byass2012)), 0.5 for the circumstances ([Hussain-Alkhateeb et al. 2019](#ref-hussain2019)), and 0.1 for pregnancy, which is in the software. (The formula as printed in the 2012 paper has one factor fewer in the denominator; the software computes it as the authors intend.)

The priors come from the probbase, except for three causes that depend on the levels of HIV and malaria the user chooses. The user guide describes “high” as more than 1 in 100 of all deaths, “low” as about 1 in 1,000 and “very low” as fewer than 1 in 10,000 ([Byass 2020](#ref-byass2020guide)). The software uses these priors:

<div id="tbl-priors">

Table 4: Priors set by the user’s choice of level

| Level    | HIV/AIDS | Malaria | Sickle cell disease (by malaria level) |
|----------|----------|---------|----------------------------------------|
| High     | 0.05     | 0.05    | 0.05                                   |
| Low      | 0.005    | 0.005   | 0.00001                                |
| Very low | 0.00001  | 0.00001 | 0.00001                                |

</div>

<a id="from-probabilities-to-results"></a>

### 5.2 From probabilities to results

<div id="box-interva" class="algorithm">

**Algorithm 4.** InterVA5 for one death

**if** age or sex is missing, or no question about the illness is answered “yes” after the check, **then** report “not assigned”, with the reason, and stop\
compute $`P_{ic}`$ for the three groups by [Equation 2](#eq-interva), in logarithms, scaling once at the end\
let $`u_i`$ be the part of the death that stays undetermined\
**if** every cause has probability 0 **then** report “every cause ruled out”, with $`u_i \leftarrow 1`$\
**Causes.** Sort $`P_{i(1)} \ge P_{i(2)} \ge \dots`$; ties follow the cause list and are flagged\
    **if** $`P_{i(1)} < 0.4`$ **then** the cause is undetermined: $`u_i \leftarrow 1`$\
    **else** report cause (1), and causes (2) and (3) where $`P_{i(m)} \ge \tfrac12 P_{i(1)}`$\
         $`u_i \leftarrow 1 - \sum_{\text{reported}} P_{i(m)}`$\
**Pregnancy.** **if** the death is not of a woman aged 12 to 49 **then** “not applicable”\
    **else if** the largest pregnancy probability is below 0.1 **then** “indeterminate”\
    **else** the most probable state\
**Circumstances.** **if** the largest probability is below 0.5 **then** “multiple”, **else** the most probable

</div>

The population’s CSMFs are averages of what was reported, with an undetermined fraction:

<a id="eq-interva-csmf"></a>

```math
\hat\pi_c = \frac1n \sum_{i=1}^{n} P_{ic}\,\mathbf 1[c \text{ reported for } i],
\qquad
\hat\pi_{\text{undetermined}} = \frac1n \sum_{i=1}^{n} u_i ,
\tag{3}
```

where $`n`$ counts the deaths that were not left out. A death with every cause ruled out is among them, as wholly undetermined. (In InSilicoVA, which has no undetermined fraction, such a death is not counted.) The CSMFs of a group are the same averages over the group’s deaths. The groups are by sex and by age: under 28 days, 28 days to 14 years, and 15 years and over. AVA can also show the CSMFs without the undetermined fraction. They are then the averages of all the $`P_{ic}`$, reported or not, and only deaths with every cause ruled out stay undetermined.

<a id="what-the-existing-software-does-2"></a>

### 5.3 What the existing software does

The R function `InterVA5` (1.1.4) takes each death in turn:

1.  **Answers.** “y” and “n”, in capitals or not, are yes and no. So are 1 and 0, in a column with no missing cell. Anything else is missing.
2.  **Deaths left out.** A death is skipped if it has no “yes” among the seven indicators of age, or among the two of sex, or among the 308 indicators of injuries, illness, pregnancy and birth. (The last 26 indicators, on alcohol, tobacco, treatment and access to care, do not count.) This looks at the answers as given, before the check. The reason is written to the log file, when one is asked for.
3.  **Data check,** by Algorithm 3E.
4.  **Probabilities.** [Equation 2](#eq-interva) is computed as a running product, not in logarithms: for each graded answer in turn, every column is multiplied by its value, and each of the three groups is then scaled to sum to 1, unless its sum is 0.
5.  **Causes.** As in Algorithm 4, with two differences of arithmetic. The comparisons with 0.4 and with half the first cause are exact comparisons of the running products, and of equal causes the first in the list is taken. Probabilities are reported as whole percentages (exact halves go to the even number), and the undetermined part is 100 minus those percentages.
6.  **Pregnancy.** The death counts as that of a woman of reproductive age if the indicator “female” and one of the three for women aged 12 to 19, 20 to 34 and 35 to 49 have an answer, “yes” or “no”. Otherwise as in Algorithm 4.
7.  **Circumstances.** As in Algorithm 4.

The CSMFs (`CSMF5` with InterVA’s rule) are [Equation 3](#eq-interva-csmf) with one difference. A death’s causes are kept if they reach both half of its first cause and its third largest probability. So a fourth cause that equals the third is kept too, beside the three reported. pyOpenVA’s own functions differ here in the other direction: a third cause, and a second cause at exactly half of the first, is usually left out of the CSMFs, though the list of each death shows it, and its probability goes to undetermined.

<a id="where-ava-differs-and-why-2"></a>

### 5.4 Where AVA differs, and why

**AVA differs:**

- Only a “yes” establishes that a woman was of reproductive age, so men, girls under 12 and women of 50 or over get “not applicable”.
- Probabilities within one part in $`10^{9}`$ count as equal, in ties and at every cut-off (0.4, half the first cause, 0.1 and 0.5). In the existing software exact ties, and exact halves of the first cause, are decided by the last digits of the arithmetic; these are common, because the grades are round numbers. AVA also works in logarithms and scales once, which gives the same probabilities with less rounding error.
- The CSMFs use exactly the causes reported.
- Probabilities are not rounded before the undetermined part is worked out.
- Deaths that cannot be assigned stay in the results, with the reason. AVA decides on “no question about the illness answered yes” after the data check, the existing software before it.

<a id="sec-insilico"></a>

## 6. InSilicoVA

InSilicoVA is a Bayesian model of all the deaths together ([McCormick et al. 2016](#ref-mccormick2016)). It differs from InterVA5 in three ways: the CSMFs are estimated, not fixed in advance; the grades keep the experts’ *order*, but their values are estimated; and a “no” counts as evidence too. The model, its priors, the handling of injuries and of impossible causes, the test of convergence and the automatic lengthening described below are the design of its authors ([McCormick et al. 2016](#ref-mccormick2016); [Li et al. 2023](#ref-li2023)) and of the existing software, and AVA takes them over. Some of them, such as the test of convergence, are described only with the software.

<a id="model-1"></a>

### 6.1 Model

In this section $`C`$ is the number of causes in the model: the 50 that are not external, less any that are impossible for every death ([Section 6.2](#sec-outside)). Let $`y_i`$ be the cause of death $`i`$, and let $`\ell(j,c) \in \{1,\dots,15\}`$ be the level of the grade $`g_{jc}`$, from N (1) to I (15). Every cell with the same grade shares one probability $`P_\ell`$:

<a id="eq-model"></a>

```math
\begin{aligned}
s_{ij} \mid y_i = c &\sim \text{Bernoulli}\big(P_{\ell(j,c)}\big) &&\text{independently over answered } j,\\
y_i &\sim \text{Categorical}(\pi_1,\dots,\pi_C),
 &\pi_c &= \frac{e^{\theta_c}}{\sum_{c'} e^{\theta_{c'}}},\\
\theta_c &\sim N(\mu, \sigma^2), &p(\mu,\sigma^2) &\propto 1,\\
P_\ell &\sim \text{Beta}\big(\alpha_\ell,\; M - \alpha_\ell\big), &\alpha_\ell &= 0.99\, M\, v_\ell,
\end{aligned}
\tag{4}
```

subject to $`10^{-4} \le P_1 \le P_2 \le \dots \le P_{15} \le 0.9999`$. Here $`v_\ell`$ is the grade’s value in [Table 1](#tbl-grades), with $`10^{-6}`$ for N. The mean of a level’s prior is therefore $`0.99\,v_\ell`$, and $`M`$ is its strength, as if the experts’ judgement of each level came from $`M`$ answers:

<a id="eq-strength"></a>

```math
M = \Big\lfloor \big\lfloor \tfrac32 n \big\rfloor \times \underset{\ell}{\mathrm{median}}
\, \#\{(j,c) : \ell(j,c) = \ell\} \Big\rfloor ,
\tag{5}
```

where $`n`$ is the number of deaths in the model. The median is over the grades. It counts the cells of the non-external causes, for the non-injury indicators that at least one of these deaths answered. Missing answers drop out of the likelihood. The 19 injury questions are not used in the model (see [Section 6.2](#sec-outside)).

Four things here are in the existing software and not in the paper: the value $`10^{-6}`$ for N (the paper has 0), the factor 0.99, the values of the bounds, and the rule for $`M`$. AVA keeps them, because they are part of the method as used. Two consequences matter when reading results. $`M`$ grows with the number of deaths, so the data move the $`P_\ell`$ very little however many deaths there are. And the lower bound sits above the prior means of N, E and D− (0.99 times $`10^{-6}`$, $`10^{-5}`$ and $`10^{-4}`$), so an answer graded “never” counts against a cause by a factor of about $`10^{-4}`$, not zero.

<a id="sec-outside"></a>

### 6.2 Deaths and causes handled outside the model

The existing software (`insilico` of InSilicoVA 1.4.2, with its default settings) prepares the data in this order, and AVA does the same except where it says **AVA differs**:

1.  **Answers.** “Y” and “N”, in capitals or not, are yes and no. Anything else is missing, except an empty cell, which stops the run with a message. **AVA differs:** an empty cell is missing.
2.  **Deaths with no “yes”** to any question about the illness are left out: the same three tests as in InterVA5 ([Section 5](#sec-interva)), on the answers as given. **AVA differs:** it makes these tests after the data check.
3.  **Data check** ([Section 4](#sec-check)). Afterwards the 22 indicators whose graded answer is “no” are turned round, so that the model sees $`s_{ij}`$.
4.  **Injuries** are taken out of the model.
5.  **Impossible causes** are marked for each death.

**Injuries.** A death with a “yes” to any of the 19 injury questions does not enter the model. It is divided among the 11 external causes $`\mathcal E`$ by a fixed rule that uses only its injury answers:

<a id="eq-injury"></a>

```math
w_{ic} = \frac{p_c \prod_{j \in \text{injury},\, x_{ij} = 1} q_{jc}}
{\sum_{c' \in \mathcal E} p_{c'} \prod_{j \in \text{injury},\, x_{ij} = 1} q_{jc'}} ,
\qquad c \in \mathcal E .
\tag{6}
```

This is [Equation 2](#eq-interva) restricted to injuries. Every other death has probability 0 for every external cause. A death from illness that also reports an injury, such as an earlier fall, is therefore counted as an injury death. If its answers ruled out all 11 causes, AVA would report it with every cause ruled out. With this probbase they cannot, because two of the 11 have no grade N there.

**Impossible causes.** Cause $`c`$ is impossible for death $`i`$, written $`\gamma_{ic} = 0`$, if

- the probbase’s grade makes it impossible given the person’s sex (`i019a`, `i019b`) or age (`i022a` to `i022n`), or whether the baby was stillborn (`i114o`): grade N with the answer “yes”, or grade I with the answer “no”;
- it is a maternal cause, and the woman was neither pregnant nor recently pregnant (`i310o` “yes”);
- it is prematurity, and the baby was born after at least 37 weeks (`i367a` “yes”); or it is birth asphyxia, and the baby was not (`i367a` “no”).

A cause that is impossible for every death is left out of the model, and its CSMF is 0.

**A death whose answers rule out every cause.** With the settings above this does not happen in practice. It can in the existing software when the data check is turned off, when the user names impossible combinations of their own, or when a product of very many small numbers becomes 0 in the computer. The existing sampler keeps such a death in the model. Its probabilities are 0 for every cause, and in each iteration it is counted under the first cause in the list, where its answers add to that cause’s counts in [Equation 7](#eq-lik). **AVA differs:** it would leave the death out and say so, because the model has no cause to give it.

**Deaths with no “yes” to any question about the illness** are left out (step 2). AVA keeps this rule as published for both methods, although “no” to every symptom is information too. **AVA differs** in a second way: it lists these deaths with the results. The existing software records them in a part of its output that is not shown when the results are printed.

<a id="estimation"></a>

### 6.3 Estimation

The posterior is explored by Markov chain Monte Carlo. Define, for the current values, each death’s evidence for cause $`c`$ and the counts of graded and other answers at each level:

<a id="eq-lik"></a>

```math
L_{ic} = \gamma_{ic} \prod_{j \text{ answered}} P_{\ell(j,c)}^{\,s_{ij}} \big(1 - P_{\ell(j,c)}\big)^{1 - s_{ij}},
\qquad
\begin{aligned}
a_\ell &= \#\{(i,j): \ell(j,y_i) = \ell,\ s_{ij} = 1\},\\
b_\ell &= \#\{(i,j): \ell(j,y_i) = \ell,\ s_{ij} = 0\}.
\end{aligned}
\tag{7}
```

Write $`B_\ell`$ for the distribution $`\text{Beta}(\alpha_\ell + a_\ell,\ M - \alpha_\ell + b_\ell)`$, and take $`P_0 = 10^{-4}`$ and $`P_{16} = 0.9999`$.

<div id="box-insilico" class="algorithm">

**Algorithm 5.** InSilicoVA in AVA: one iteration

**1. Levels.** **for** $`\ell = 1, \dots, 15`$, between the lower neighbour’s new value and the upper neighbour’s old one:\
    **if** $`B_\ell`$ puts less than $`10^{-8}`$ of its probability between $`P_{\ell-1}`$ and $`P_{\ell+1}`$ **then** $`P_\ell \leftarrow \tfrac12 (P_{\ell-1} + P_{\ell+1})`$\
    **else** draw $`P_\ell \sim B_\ell`$, restricted to $`(P_{\ell-1},\, P_{\ell+1})`$\
**2. Causes.** **for** each death $`i`$:\
    $`p_{ic} \leftarrow \pi_c L_{ic} \big/ \sum_{c'} \pi_{c'} L_{ic'}`$; draw $`y_i \sim \text{Categorical}(p_{i1}, \dots, p_{iC})`$\
**3. CSMFs.** **for** each possible cause $`c`$ in turn, with $`n_c = \#\{i : y_i = c\}`$:\
    propose $`\theta_c^* \sim N(\theta_c,\ \tau_c^2)`$, and let $`\pi^*`$ be the CSMFs it gives\
    accept with probability $`\min\left\{1,\ \prod_{k} \left(\dfrac{\pi_k^*}{\pi_k}\right)^{n_k} \exp\left[\dfrac{(\theta_c - \mu)^2 - (\theta_c^* - \mu)^2}{2\sigma^2}\right]\right\}`$\
**4. Spread of the CSMFs.** With $`\bar\theta`$ the mean of the $`\theta_c`$:\
    draw $`\mu \sim N(\bar\theta,\ \sigma^2/C)`$\
    draw $`\sigma^2 \sim \text{Inverse-Gamma}\big(\tfrac C2 - 1,\ \tfrac12 \sum_c (\theta_c - \mu)^2\big)`$\
**5.** During the first half of the first run ($`T/2`$ of $`T`$ iterations), and not after it: every 50 iterations, adjust each $`\tau_c`$ towards 44% acceptance\
**6.** After burn-in, every 10th iteration: keep $`\pi`$, and add $`p_{ic}`$ to its running total

</div>

$`C`$ in steps 3 and 4 counts the possible causes. Step 1 draws from the exact restricted distribution by adaptive rejection sampling ([Gilks and Wild 1992](#ref-gilks1992)), on the logarithm of $`P_\ell`$, where the density has the shape that this method needs (log-concave). Step 4 is the exact draw under the flat prior of [Equation 4](#eq-model); before it, all the $`\theta_c`$ are moved by the same amount so that $`\bar\theta = 0`$, which changes no CSMF. Step 5 follows the idea of Roberts and Rosenthal ([2009](#ref-roberts2009)): each $`\tau_c`$ starts at 0.5 and is multiplied by $`\exp\{(r_c - 0.44) \times 2/\sqrt{b}\}`$ after the $`b`$-th batch of 50, where $`r_c`$ is the proportion of that batch’s proposals accepted; it stays between $`10^{-4}`$ and 10. Probabilities are computed in logarithms, and a cause whose probability is less than $`e^{-40}`$ times that of the death’s most probable cause gets 0.

The chain starts with the levels at the experts’ values, moved inside the bounds where they are not (N, E and D− just above $`10^{-4}`$, each at least 5% above the one below, and I at 0.9), with $`\mu = 0`$ and $`\sigma^2 = 1`$, and with $`\theta_c = \log(n_c + \tfrac12)`$, where $`n_c`$ counts causes drawn while every cause is equally common. (Were all the $`\theta_c`$ equal at first, $`\sigma^2`$ would be drawn close to 0 and hold them there.)

<a id="what-the-existing-sampler-does"></a>

#### 6.3.1 What the existing sampler does

The sampler of InSilicoVA 1.4.2 (Java, `InsilicoSampler2`) is the method’s own, written by its authors. It draws from the same model with the same four kinds of update, in another order and with other proposals.

<div id="box-insilico-existing" class="algorithm">

**Algorithm 5E.** InSilicoVA in the existing sampler: one iteration

**1. Causes.** **for** each death $`i`$: draw $`y_i \sim \text{Categorical}(p_{i1}, \dots, p_{iC})`$, with $`p_{ic}`$ from step 5 of the last iteration\
**2. Spread of the CSMFs.**\
    draw $`\mu \sim N(\bar\theta,\ \sigma^2/C)`$\
    draw $`\sigma^2 \sim \text{Inverse-Gamma}\big(\tfrac{C-1}{2},\ \tfrac12 \sum_c (\theta_c - \mu)^2\big)`$\
**3. CSMFs,** all at once. The first possible cause in the list is the reference: its $`\theta`$ stays at 1\
    propose $`\theta_c^* \sim N(\theta_c,\ 0.1^2)`$ for every other possible cause, and let $`\pi^*`$ be the CSMFs they give\
    accept them all, or none, with probability $`\min\left\{1,\ \prod_{k} \left(\dfrac{\pi_k^*}{\pi_k}\right)^{n_k} \exp\left[\sum_c \dfrac{(\theta_c - \mu)^2 - (\theta_c^* - \mu)^2}{2\sigma^2}\right]\right\}`$\
         (here each cause that is impossible for every death adds 1 to $`\sum_{c'} e^{\theta_{c'}}`$)\
**4. Levels.** **for** $`\ell = 15, \dots, 1`$, between the upper neighbour’s new value and the lower neighbour’s old one:\
    **if** the lower limit is not below the upper **then** $`P_\ell \leftarrow`$ the upper limit\
    **else if** $`B_\ell`$ puts less than $`10^{-8}`$ of its probability between them **then** $`P_\ell \leftarrow`$ their midpoint\
    **else** draw $`P_\ell \sim B_\ell`$, restricted to that interval, by inverting its distribution function\
**5.** **for** each death $`i`$: $`p_{ic} \leftarrow \pi_c L_{ic} \big/ \sum_{c'} \pi_{c'} L_{ic'}`$, as plain products\
**6.** After burn-in, every 10th iteration: keep $`\pi`$ and the $`P_\ell`$, and add $`p_{ic}`$ to its running total

</div>

The chain starts with each level at $`0.0001 + 0.9998\, v_\ell`$ (with $`v = 0`$ for N; the first time step 4 is made, the lower neighbour’s old value is $`v`$ itself). It starts with $`\mu = 0`$, $`\sigma^2 = 1`$, the reference cause’s $`\theta`$ at 1 (and, when the reference is the first of the 61, the next possible cause’s too) and every other $`\theta_c = \log(100\,u_c)`$, with $`u_c`$ uniform on $`(0, 1)`$. The step size 0.1 is the setting `jump.scale`; it is the same for every cause and stays as set. Two random number generators are started from the one seed: Java’s own, for the causes, the levels and the acceptance, and a Mersenne Twister for the normal and gamma draws. In R a seed therefore fixes the run. In pyOpenVA’s sampler, a C++ version of this one, the seed starts a second generator and the draws come from the first, so every run uses the same random numbers. The two samplers also treat the lowest grade, N, differently: R draws its level and AVA does the same, while in pyOpenVA’s sampler it stays at 0. There a “yes” graded N for a cause rules the cause out; in R and AVA it makes the cause very unlikely.

**Levels set to a midpoint.** In the levels’ update, when less than $`10^{-8}`$ of a level’s unrestricted distribution lies between its neighbours, the existing software sets the level to the midpoint between them, and gives no message. For N, and sometimes E, this usually happens in files of several hundred deaths, whether or not the answers follow the experts’ order: the lower bound, $`10^{-4}`$, is above the grade’s prior mean, and the prior is stronger the more deaths there are. It has almost no effect on the results. For a grade whose prior mean is above the bound, such as D, it is a sign that the data do not follow the experts’ order. With real deaths it happens to several of the low grades in nearly every iteration. We compared it with drawing every level, on two collections of deaths whose causes are known from elsewhere (hospital diagnoses and physicians’ reviews). Single deaths were assigned about equally well. With every level drawn, the CSMFs were further from the hospital diagnoses, because the low grades then run together, and about as far from the physicians’ causes. So the midpoint serves the method well. What lies behind it is a feature of the model: each grade has one probability, and the probabilities are held in the experts’ order, which these answers do not follow. AVA follows the existing software, and says which levels were set this way: on the Results page those that the data led to, and in the log all of them, with the reason.

<a id="where-ava-differs-and-why-3"></a>

#### 6.3.2 Where AVA differs, and why

**AVA differs** in how the answer is found, not in the model. Three differences can change results:

- Step 3 moves one cause at a time, with a step size that adapts. The existing sampler moves all causes at once with one step size, the setting `jump.scale`. Its proposals are accepted less and less often as deaths increase: 52% of the time with 200 deaths, 2% with 10,000.
- No cause is the reference. Holding one $`\theta`$ fixed is a usual way to identify such a model, and does not change it, because only the differences between the $`\theta_c`$ matter. But the reference’s CSMF can then rise only if all the other $`\theta_c`$ fall together, which takes many small steps. The reference starts with about 0.1% of the deaths when 50 causes are possible ($`e^1`$ against a mean of 50 for each other cause).
- Impossible causes are left out of every sum. In the existing sampler each cause that is impossible for every death counts as 1 in the sums that scale the CSMFs in step 3. With $`k`$ such causes after it in the list, a small CSMF of the reference settles near $`e/(e+k)`$ of what the deaths assigned to it would give: about 0.6 of it for deaths of all ages ($`k = 2`$, the two stillbirth causes), and less when more causes are impossible.

**The first cause in the list.** These last three points act together, and concern above all whichever possible cause is listed first; with some seeds a cause further down was held near zero too. For most files that is sepsis. For 4,100 real deaths in a national sample, the existing sampler gave sepsis at most 0.03% of the deaths in each of five runs, though its own probabilities for those deaths support 0.7% of the deaths not from injury. AVA held no cause near zero there. We tested the reason on 150 made-up deaths, 9% of them from sepsis. With sepsis first, the existing sampler gave it 0.05%. With diarrhoeal diseases put first and nothing else changed, sepsis had 8.7%, and diarrhoeal diseases went from 25% to 3%. The test of convergence looks only at causes above 2%, so it often does not show this.

The other differences change little or nothing in what is estimated:

- The variance is drawn with shape $`C/2 - 1`$, which is what the flat prior on $`\sigma^2`$ in [Equation 4](#eq-model) gives. The existing sampler’s $`(C-1)/2`$ follows the paper’s own algorithm, which has $`C-1`$ degrees of freedom. It is what a flat prior on $`\sigma`$ gives, an equally reasonable choice. With 50 causes the shapes are 24 and 24.5.
- The order of the updates and the way a level is drawn differ. Neither changes what is estimated. Going up the levels or down them decides which neighbour’s value is the new one.
- The seed fixes the run on any machine. Every random number is a function of the seed, the iteration, its purpose and the death, cause or level it is for. The same data, settings and seed give the same results on any number of processors.

<a id="sec-convergence"></a>

### 6.4 Run length and convergence

By default a run has 4,000 iterations, of which the first half is burn-in, and every 10th of the rest is kept: 200 draws. These are the existing software’s defaults (pyOpenVA’s Customizable mode begins with 3,000 iterations), and AVA takes them over. Convergence is judged for every non-external cause with a mean CSMF above 0.02, by the test of Heidelberger and Welch ([1983](#ref-heidelberger1983)): the retained draws must look stationary at the 5% level, after discarding up to four tenths of them in steps of a tenth, and the half-width of the 95% interval of the mean must be within 10% of the mean. This too is the existing software’s design (`csmf.diag`, with the test as the R package coda makes it ([Plummer et al. 2006](#ref-plummer2006))). **AVA differs** in three ways:

- The 0.02 is a fraction of all the deaths analysed. In the existing software it is a fraction of the deaths in the model, without those from injury.
- A run also counts as not converged if no cause was above 0.02. In the existing software the test cannot be made then: the first time, this counts as not converged, and after a lengthening it stops the run.
- A run also counts as not converged if the CSMFs are further than 0.4 (half the sum of the absolute differences) from the average of the deaths’ own probabilities. A chain that is stuck can pass the test of its draws, but not this.

<div id="box-extend" class="algorithm">

**Algorithm 6.** Automatic lengthening

run $`T`$ iterations (4,000), treat the first $`T/2`$ as burn-in, and test\
**if** not converged **then** run $`T`$ more, treat the first $`T`$ as burn-in, and test\
**if** still not converged **then** run $`2T`$ more, treat the first $`2T`$ as burn-in, and test\
**if** still not converged **then** stop, and name the causes that did not converge

</div>

The test of the draws is what lengthens a run. The comparison with the deaths’ own probabilities is made once, at the end.

Results come from every 10th iteration of the last part: 200, 400 or 800 draws. Automatic lengthening, and by these amounts, is the existing software’s design. **AVA differs:** a longer run continues the chain exactly where it stopped. The existing software starts a new sampler for each lengthening. It hands over $`\theta`$, $`\mu`$, $`\sigma^2`$ and the levels’ last values. Only the lower limits of the first levels’ update go back to the experts’ values. Both random number generators start again from the seed. This matters little, because the draws made before the lengthening are not used.

<a id="results"></a>

### 6.5 Results

**Each death.** The probability of cause $`c`$, written $`\bar p_{ic}`$, is the average of $`p_{ic}`$ over the kept iterations. The top cause is the one with the largest average; ties follow the cause list. So far AVA and the existing software do the same. **AVA differs** in three ways:

- It always gives the 2.5% and 97.5% quantiles of $`p_{ic}`$ over the same iterations. They show how far the probability depends on what the model learned: $`\pi`$, and the grades’ probabilities. The existing software gives them on request (`get.indiv`), worked out again from the kept $`\pi`$ and $`P_\ell`$.
- Deaths from injury and external causes have no such interval, because a fixed rule sets their probabilities. A death whose answers rule out every cause has no probabilities, and AVA says so.
- The deaths stay in the order of the file. The existing software lists the injury deaths after the others.

**Few deaths.** With a handful of deaths the model has no stable answer: the flat prior on $`\sigma^2`$ then leaves the posterior improper, or nearly so, and the results change with the seed and the length of the run. AVA runs InSilicoVA with 20 or more deaths in the model, and warns below 100. The existing R software runs with two deaths or more in the model. pyOpenVA asks for at least 100.

**The population.** With $`n`$ deaths in the model and $`m`$ injury deaths, whose fixed probabilities are $`w_{ic}`$, each kept draw $`\pi^{(t)}`$ gives

<a id="eq-combine"></a>

```math
\pi^{(t)}_{c,\text{all}} =
\begin{cases}
\dfrac{n}{n+m}\, \pi^{(t)}_c & c \text{ not external,}\\[2ex]
\dfrac{1}{n+m} \displaystyle\sum_{i \text{ injury}} w_{ic} & c \text{ external.}
\end{cases}
\tag{8}
```

AVA reports the mean and the 2.5% and 97.5% quantiles of these draws (definition 7 of [Hyndman and Fan 1996](#ref-hyndman1996)). The CSMFs of external causes have no interval, because the rule that sets them is fixed. The existing software computes the same, and its summary adds the median and the standard deviation.

**Groups by age and sex.** For a group $`H`$ of deaths, the CSMF is the average of the individual probabilities, $`\hat\pi_{Hc} = \frac{1}{|H|} \sum_{i \in H} \bar p_{ic}`$, with $`\bar p_{ic} = w_{ic}`$ for a death from injury. For all the deaths together AVA reports [Equation 8](#eq-combine) instead, so the two differ a little: the model’s own CSMFs leave some room for causes that hardly occur. A group that holds every death is given [Equation 8](#eq-combine) too.

**AVA differs:** it adds an interval to a group’s CSMFs that allows for the deaths being a sample. pyOpenVA gives the averages. In R, `get.indiv` can give an interval for a group: the quantiles, over the kept draws, of the group’s average $`p_{ic}`$. That shows the uncertainty of $`\pi`$ and the grades’ probabilities. In AVA, in each kept iteration $`t`$ every one of the group’s $`n_H`$ deaths in the model gets a random weight $`\omega_i \sim \text{Exponential}(1)`$, and

<a id="eq-group"></a>

```math
\pi^{(t)}_{Hc} = \frac{n_H}{|H|}\,
\frac{\sum_{i} \omega_i\, \mathbf 1[y_i^{(t)} = c]}{\sum_{i} \omega_i} .
\tag{9}
```

The interval of a cause that is not external runs between the 2.5% and 97.5% quantiles of these. An external cause has the same CSMF in every draw, $`\frac{1}{|H|} \sum_{i \in H} w_{ic}`$ over the group’s injury deaths, and so no interval. This is the Bayesian bootstrap ([Rubin 1981](#ref-rubin1981)). It allows for both kinds of uncertainty: which cause each death had, and which deaths happened to be in the data. So a group’s interval means the same as the interval for all the deaths, and is wider the fewer deaths the group has.

<a id="sec-sizes"></a>

## 7. How far the results are from the existing software’s

AVA offers the same methods, with revisions to the conversion, the data check and the sampler, so its results are not the same. How far they move depends on the data. In the first three rows the existing software also converted the file:

<div id="tbl-sizes">

Table 5: The existing software’s data check and method against AVA’s. The distance is half the sum of the absolute differences. InSilicoVA was run with several seeds on each side.

| Data | Method | Deaths with another most probable cause | Distance between the CSMFs |
|:---|:---|---:|---:|
| Made-up VA data for about 1,000 deaths, tidy answers | InterVA5 | under 1% | 0.002 |
| The built-in example, made-up VA data for 103 deaths, against pyOpenVA | InterVA5 | 4% | 0.04 |
| The same example, against pyOpenVA | InSilicoVA | 10 to 12% | 0.09 to 0.11 |
| 7,700 hospital deaths of adults, same indicators | InterVA5 | 12% | 0.07 |
| The same | InSilicoVA | 13% | 0.09 |
| 4,100 deaths in a national sample, aged 12 and over, same indicators | InterVA5 | 7% | 0.03 |
| The same | InSilicoVA | 9% | 0.04 |

</div>

- Most of the difference comes from the data check. The existing check can write a screening answer from its follow-up, and AVA’s removes follow-ups that contradict their screening question, where the questionnaire ties the two together ([Section 4](#sec-check)). From the same checked answers InterVA5’s probabilities are the same for all the deaths in the last four rows, and InSilicoVA gives another most probable cause for 1% of them. Where a changed grade applies ([Section 1](#sec-notation)), InterVA5’s probabilities can differ too.
- The whole existing route can also leave more deaths out. It leaves out deaths whose sex or age is written in a form it does not expect, such as with a capital letter, and deaths with no answer it counts.

<a id="sec-known"></a>

## 8. How close the results are to known causes

The two collections of real deaths in [Table 5](#tbl-sizes) have causes assigned by others: from hospital records, and by physicians who read the VA interview data. [Table 6](#tbl-known) compares both programs with them, over the deaths that both give a result. The website’s page [AVA compared with the R versions](https://verbalautopsy.org/comparison.html) explains the measures, and describes and credits the data.

<div id="tbl-known">

Table 6: The existing software → AVA, against the known causes. Bold: the 95% interval of the difference leaves out 0. InSilicoVA is the mean of five seeds on each side.

| Deaths | Method | Most probable cause right | Mean CCC | CSMF accuracy |
|:---|:---|---:|---:|---:|
| 7,700 adults in hospital, 31 causes | InterVA5 | **29.9 → 32.0%** | **0.247 → 0.287** | 0.803 → 0.801 |
| The same | InSilicoVA | **31.6 → 34.1%** | **0.278 → 0.332** | 0.777 → 0.783 |
| 4,100 deaths in a national sample, aged 12 and over, 31 causes | InterVA5 | **46.9 → 46.2%** | 0.328 → 0.326 | 0.802 → 0.797 |
| The same | InSilicoVA | 50.3 → 49.7% | 0.370 → 0.365 | **0.793 → 0.785** |

</div>

The measures are those usual for verbal autopsy ([Murray et al. 2011](#ref-murray2011)). Chance-corrected concordance (CCC), in the form corrected in 2014 ([Murray, Lozano, Flaxman, Vahdatpour, et al. 2014](#ref-murray2014erratum)), is about single deaths: 0 is chance and 1 is perfect. CSMF accuracy is about the population: 1 is perfect.

For single deaths AVA was somewhat closer to the known causes for the adults in hospital, and there was little difference in the national sample. For the CSMFs there was little between the two programs. Nearly all of the difference comes from the data check ([Section 7](#sec-sizes)).

AVA’s advantage for the hospital deaths is almost all in deaths from injury, 15% of them. For the other deaths the two programs were right about equally often. Some causes AVA found less often: suicide in the hospital deaths with InterVA5, and homicide in the national sample. Most of this comes from one rule, about answers on suicide and violence that contradict each other, which we settled after looking at these same deaths. Without it the gain nearly disappears, and R’s CSMFs are slightly closer for the hospital deaths. The comparison should be repeated with deaths that played no part in AVA’s development.

The hospital data came with their collection’s own questionnaire. We matched its questions to WHO 2016’s ourselves, and the matching covers 176 of the 353 indicators. Both programs started from the same matched answers. InSilicoVA ran with its usual settings on both sides: 4,000 iterations, and more when a run has not settled.

The adults in hospital come from the collection that InterVA5’s authors used for part of the probbase ([Byass et al. 2019](#ref-byass2019)). Both methods use the probbase, so the scores for these deaths may be somewhat better than they would be with new data. This affects the existing software and AVA alike.

Some of these numbers can be set beside published ones. CCC can be compared where the lists of causes are alike. CSMF accuracy depends on the causes of death in the collection, so it can be compared only between studies that score in the same way. [Table 6](#tbl-known) scores each collection once, as it is. Studies of hospital deaths usually take the median over many test sets whose CSMFs are drawn at random ([Murray et al. 2011](#ref-murray2011)). Scored so, over 500 such sets, the adults in hospital give 0.61 with the existing InterVA5 and 0.63 with AVA’s, and 0.61 and 0.64 with InSilicoVA. A published evaluation of InterVA-4 on adults from the same collection found a median of 0.625, and of 0.238 for CCC, when the VA data included what the family knew from health care, and 0.611 and 0.234 when they did not ([<span class="nocase">Murray, Lozano, Flaxman, Serina, et al.</span> 2014](#ref-murray2014)). It used another, shorter list of causes than the collection’s own, so the comparison is rough.

How well InSilicoVA does on this collection has been debated. One evaluation found it less accurate than Tariff 2.0 ([Flaxman et al. 2018](#ref-flaxman2018)), and InSilicoVA’s authors, among them the author of AVA, could not reproduce those results ([Li et al. 2020](#ref-li2020)). A review of the collection calls it a valuable reference that has to be interpreted with care, because the hospitals’ and the families’ accounts are sometimes inconsistent, and because deaths in large hospitals differ from deaths in the community ([Byass 2014](#ref-byass2014)).

For scale, if every cause were given the same CSMF, the CSMF accuracy would be about 0.72 for the adults in hospital and 0.48 for the national sample.

Deaths in another place may give another answer. With either program the most probable cause was the known one for 30 to 50% of the deaths.

<a id="sec-limits"></a>

## 9. What the results do not tell you

- Both methods assume that answers are independent once the cause is known. In fact some go together, such as fever and chills, so the probabilities for single deaths are more extreme than they should be.
- Both depend on the experts’ grades. A grade that is off affects every result.
- An InterVA5 probability and an InSilicoVA probability are not comparable. They come from different models, and InterVA5, by design, does not use a “no”.

<a id="references"></a>

## References

<div id="refs" class="references csl-bib-body hanging-indent">

<div id="ref-byass2014" class="csl-entry">

Byass, Peter. 2014. ‘Usefulness of the Population Health Metrics Research Consortium Gold Standard Verbal Autopsy Data for General Verbal Autopsy Methods’. *BMC Medicine* 12: 23. <https://doi.org/10.1186/1741-7015-12-23>.

</div>

<div id="ref-byass2020guide" class="csl-entry">

Byass, Peter. 2020. *InterVA-5.1 User Guide*. <https://github.com/peterbyass/InterVA-5/blob/master/Download%20of%20InterVA-5%20software/InterVA-5.1%20UG.pdf>.

</div>

<div id="ref-byass2012" class="csl-entry">

Byass, Peter, Daniel Chandramohan, Samuel J. Clark, et al. 2012. ‘Strengthening Standardised Interpretation of Verbal Autopsy Data: The New InterVA-4 Tool’. *Global Health Action* 5 (1): 19281. <https://doi.org/10.3402/gha.v5i0.19281>.

</div>

<div id="ref-byass2019" class="csl-entry">

Byass, Peter, Laith Hussain-Alkhateeb, Lucia D’Ambruoso, et al. 2019. ‘An Integrated Approach to Processing WHO-2016 Verbal Autopsy Data: The InterVA-5 Model’. *BMC Medicine* 17: 102. <https://doi.org/10.1186/s12916-019-1333-6>.

</div>

<div id="ref-flaxman2018" class="csl-entry">

Flaxman, Abraham D., Jonathan C. Joseph, Christopher J. L. Murray, Ian Douglas Riley, and Alan D. Lopez. 2018. ‘Performance of InSilicoVA for Assigning Causes of Death to Verbal Autopsies: Multisite Validation Study Using Clinical Diagnostic Gold Standards’. *BMC Medicine* 16: 56. <https://doi.org/10.1186/s12916-018-1039-1>.

</div>

<div id="ref-gilks1992" class="csl-entry">

Gilks, W. R., and P. Wild. 1992. ‘Adaptive Rejection Sampling for Gibbs Sampling’. *Applied Statistics* 41 (2): 337–48. <https://doi.org/10.2307/2347565>.

</div>

<div id="ref-heidelberger1983" class="csl-entry">

Heidelberger, Philip, and Peter D. Welch. 1983. ‘Simulation Run Length Control in the Presence of an Initial Transient’. *Operations Research* 31 (6): 1109–44. <https://doi.org/10.1287/opre.31.6.1109>.

</div>

<div id="ref-hussain2019" class="csl-entry">

Hussain-Alkhateeb, Laith, Lucia D’Ambruoso, Stephen Tollman, et al. 2019. ‘Enhancing the Value of Mortality Data for Health Systems: Adding Circumstances Of Mortality CATegories (COMCATs) to Deaths Investigated by Verbal Autopsy’. *Global Health Action* 12 (1): 1680068. <https://doi.org/10.1080/16549716.2019.1680068>.

</div>

<div id="ref-hyndman1996" class="csl-entry">

Hyndman, Rob J., and Yanan Fan. 1996. ‘Sample Quantiles in Statistical Packages’. *The American Statistician* 50 (4): 361–65. <https://doi.org/10.1080/00031305.1996.10473566>.

</div>

<div id="ref-leitao2013" class="csl-entry">

<span class="nocase">Leitao, Jordana, Daniel Chandramohan, Peter Byass, et al.</span> 2013. ‘Revising the WHO Verbal Autopsy Instrument to Facilitate Routine Cause-of-Death Monitoring’. *Global Health Action* 6 (1): 21518. <https://doi.org/10.3402/gha.v6i0.21518>.

</div>

<div id="ref-li2020" class="csl-entry">

Li, Zehang Richard, Tyler H. McCormick, and Samuel J. Clark. 2020. ‘Non-Confirming Replication of “Performance of InSilicoVA for Assigning Causes of Death to Verbal Autopsies: Multisite Validation Study Using Clinical Diagnostic Gold Standards,” by Flaxman Et Al.’ *BMC Medicine* 18: 69. <https://doi.org/10.1186/s12916-020-01518-9>.

</div>

<div id="ref-li2023" class="csl-entry">

Li, Zehang Richard, Jason Thomas, Eungang Choi, Tyler H. McCormick, and Samuel J. Clark. 2023. ‘The <span class="nocase">openVA</span> Toolkit for Verbal Autopsies’. *The R Journal* 14 (4): 316–34. <https://doi.org/10.32614/RJ-2023-020>.

</div>

<div id="ref-mccormick2016" class="csl-entry">

McCormick, Tyler H., Zehang Richard Li, Clara Calvert, Amelia C. Crampin, Kathleen Kahn, and Samuel J. Clark. 2016. ‘Probabilistic Cause-of-Death Assignment Using Verbal Autopsies’. *Journal of the American Statistical Association* 111 (515): 1036–49. <https://doi.org/10.1080/01621459.2016.1152191>.

</div>

<div id="ref-murray2014" class="csl-entry">

<span class="nocase">Murray, Christopher J. L., Rafael Lozano, Abraham D. Flaxman, Peter Serina, et al.</span> 2014. ‘Using Verbal Autopsy to Measure Causes of Death: The Comparative Performance of Existing Methods’. *BMC Medicine* 12: 5. <https://doi.org/10.1186/1741-7015-12-5>.

</div>

<div id="ref-murray2011" class="csl-entry">

Murray, Christopher J. L., Rafael Lozano, Abraham D. Flaxman, Alireza Vahdatpour, and Alan D. Lopez. 2011. ‘Robust Metrics for Assessing the Performance of Different Verbal Autopsy Cause Assignment Methods in Validation Studies’. *Population Health Metrics* 9: 28. <https://doi.org/10.1186/1478-7954-9-28>.

</div>

<div id="ref-murray2014erratum" class="csl-entry">

Murray, Christopher J. L., Rafael Lozano, Abraham D. Flaxman, Alireza Vahdatpour, and Alan D. Lopez. 2014. ‘Erratum to: Robust Metrics for Assessing the Performance of Different Verbal Autopsy Cause Assignment Methods in Validation Studies’. *Population Health Metrics* 12: 7. <https://doi.org/10.1186/1478-7954-12-7>.

</div>

<div id="ref-nichols2018" class="csl-entry">

Nichols, Erin K., Peter Byass, Daniel Chandramohan, et al. 2018. ‘The WHO 2016 Verbal Autopsy Instrument: An International Standard Suitable for Automated Analysis by InterVA, InSilicoVA, and Tariff 2.0’. *PLOS Medicine* 15 (1): e1002486. <https://doi.org/10.1371/journal.pmed.1002486>.

</div>

<div id="ref-plummer2006" class="csl-entry">

Plummer, Martyn, Nicky Best, Kate Cowles, and Karen Vines. 2006. ‘CODA: Convergence Diagnosis and Output Analysis for MCMC’. *R News* 6 (1): 7–11. <https://www.r-project.org/doc/Rnews/Rnews_2006-1.pdf>.

</div>

<div id="ref-roberts2009" class="csl-entry">

Roberts, Gareth O., and Jeffrey S. Rosenthal. 2009. ‘Examples of Adaptive MCMC’. *Journal of Computational and Graphical Statistics* 18 (2): 349–67. <https://doi.org/10.1198/jcgs.2009.06134>.

</div>

<div id="ref-rubin1981" class="csl-entry">

Rubin, Donald B. 1981. ‘The Bayesian Bootstrap’. *The Annals of Statistics* 9 (1): 130–34. <https://doi.org/10.1214/aos/1176345338>.

</div>

</div>
