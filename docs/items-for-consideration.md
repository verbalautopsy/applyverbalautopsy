<!-- Made by make.py from items-for-consideration.qmd, 639b0ea93117: change that, not this. -->

# Items for consideration in the openVA software
Samuel J. Clark
2026-12-27

The openVA software turns verbal autopsy (VA) data into causes of death. Many people around the world rely on it, and I’m one of its authors. In 2026 I wrote a new program, [AVA](https://verbalautopsy.org), that builds on it. To do that I went through the packages closely, reading the code and running tests, with the help of an AI assistant (Claude), and noted things that may deserve another look. They are collected here as **items for consideration (IFC)**, so that anyone who uses the software can see whether an item touches their data, and what they can do.

Your data may not meet most of these items, and several of them concern my own work. If I have misread something, please tell me. I’ll offer the items to the packages’ own repositories on GitHub as issues, and [that’s the best place to discuss them](#comments).

<a id="thanks"></a>

### Thanks

Verbal autopsy is analysed openly, reproducibly and at no cost around the world because of this work:

- **InterVA:** Peter Byass, who gave the field a clear, standard and freely available method, and the colleagues who worked on it with him. The article on InterVA-5 is by Peter Byass, Laith Hussain-Alkhateeb, Lucia D’Ambruoso, Samuel Clark, Justine Davies, Edward Fottrell, Jon Bird, Chodziwadziwa Kabudula, Stephen Tollman, Kathleen Kahn, Linus Schiöler and Max Petzold. Its table of expert judgements, the probbase, is what InterVA5 and InSilicoVA both build on. AVA uses it too.
- **InSilicoVA:** Tyler McCormick, Zehang Richard Li, Clara Calvert, Amelia Crampin, Kathleen Kahn and me, for a model that learns from all the deaths together and says how sure it is. Richard Li maintains its R package, written with Tyler McCormick and me.
- **The R packages InterVA5 and openVA:** Richard Li, who maintains both. InterVA5 is his work with Jason Thomas, Peter Byass, Tyler McCormick, Matthew Boyas and me, and openVA with Jason Thomas, Tyler McCormick and me.
- **CrossVA,** in R: Jason Thomas, Eungang Choi, Zehang Li, Nicolas Maire, Tyler McCormick, Peter Byass and me, made available by WHO and the Bloomberg Data for Health Initiative.
- **pyCrossVA:** ekarpinskiMITRE, pkmitre, owentrigueros, Peter Choi, Yue Chu and Jason Thomas (as the package lists them), who made it possible to go from the WHO questionnaires to the methods in one step. AVA’s tables start from them.
- **vacheck, interva and pyinsilicova:** Jason Thomas, with Sherry Zhao on the last two, who brought the methods to Python.
- **pyOpenVA:** Jason Thomas, with Sherry Zhao and Eungang (Peter) Choi, who put all of this within reach of people who don’t write code. Robert Mswia and Martin Bratschi helped to shape the idea, and the CRVS Improvement programme at Vital Strategies supported it. AVA’s functions are modelled on it.
- **The World Health Organization** and its partners, for the questionnaires; the interviewers who ask the questions; and the families who answer them.

<a id="touch"></a>

### Does this touch my results?

It depends on the version of the questionnaire, on the program that converted the answers, and on the method.

| If you used | Please look at |
|:---|:---|
| pyOpenVA | Sections 1 and 2, then 3 for InterVA5 or 4 for InSilicoVA. pyOpenVA converts every file with the table for WHO 2016 v1.5.1 |
| pyCrossVA with WHO 2016 data | Section 1. Several items depend on the version of the form: each says which |
| pyCrossVA with WHO 2012 data | [The part on WHO 2012](#f237) |
| CrossVA in R | Section 1 is about pyCrossVA. CrossVA is a separate program, which I haven’t gone through in the same way. The items I met are in [section 6](#six) |
| openVA in R (`codeVA`) | The sections for your method, and [section 6](#six) |
| InterVA5 in R or Python | Sections 2 and 3 |
| InSilicoVA in R or Python | Sections 2 and 4 |

**What you can do:**

1.  Keep the file as it was collected, the converted file, the log of the data check, and the versions of the programs. With these, every item can be looked at later.
2.  Read the items that concern you. Each main item says when it matters and what to look at in your data.
3.  If an item applies to your data, there is often a simple step before the run that avoids it, and the item gives it. Then run again and compare.

**How much could it change?** Where I measured a size, the item gives it. For most items I don’t know it, and it will differ from one dataset to another. I’m not suggesting that published results have to be done again. If you have the data at hand, comparing two runs is the best way to find out.

<a id="where-to-look-first"></a>

### Where to look first

| Item | Package | It matters if | What was seen |
|:---|:---|:---|:---|
| [Durations in months beside limits in days](#f173) | pyCrossVA | the form is WHO 2016 v1.5 or v1.5.1 | Five lengths of illness are almost never “yes” |
| [“Yes” and “YES” beside “yes”](#f217) | pyCrossVA | answers are written with capitals | Every such “yes” is read as “no” |
| [Follow-ups not asked are recorded as “no”](#f242) | pyCrossVA | you run InSilicoVA | “No” for 20 follow-up questions, which InSilicoVA counts as evidence |
| [99 and 88 read as numbers](#f087) | pyCrossVA | the form is v1.5 to v1.5.3 | “Don’t know” can become evidence for obstructed labour or abortion |
| [The data check can fill in or change answers](#f169) | InterVA5, InSilicoVA | two answers don’t agree | 235 answers filled in or changed for 200 example deaths |
| [Delivery answers of women who died after delivery](#f028) | InterVA5’s probbase | the form is v1.4.1, v1.5 or v1.5.1 | A death from bleeding after delivery may be left without a cause |
| [A level set to a midpoint](#f164) | InSilicoVA | always possible | Drawing it would move the CSMFs of the example deaths by a total of 8 to 9 percentage points |
| [The CSMF sampler’s steps with many deaths](#f183) | InSilicoVA | you have thousands of deaths | At 10,000 deaths the intervals are best read with care |
| [The first cause in the list can stay near zero](#f258) | InSilicoVA | the first possible cause in the list has a few percent of the deaths | On about 4,100 real deaths in a national sample the first cause gets at most 0.03%, where the deaths’ own probabilities support 0.7% (of the deaths not from injury) |
| [The seed](#f062) | pyinsilicova, pyOpenVA | you compare runs with different seeds | Every run is the same chain, whatever seed is chosen |
| [WHO 2012: some questions the other way round](#f237) | pyCrossVA | the form is WHO 2012 | Short fevers are recorded as long, and mothers without the vaccine as vaccinated |

<a id="how-to-read-the-items"></a>

### How to read the items

- **Seen by.** *Ran* means that the package was run on made-up answers, or on data where that is said, and showed what the item describes. *Read* means that it was seen in the code or the tables and not run, so it’s more tentative.
- **The numbers IFC-…** are references. AVA’s source code uses the same numbers, written F-…. `i147o` and the like are InterVA5’s names for the questions.
- **The 200 example deaths** are the made-up deaths that come with the R packages.
- **CSMF** is the cause-specific mortality fraction: the fraction of the deaths that a cause has. A **grade** is a letter in the probbase, from I (always) down to N (never).
- **A total of 8 percentage points** (a total variation of 0.08) means that the CSMFs of some causes rise by 8 percentage points in all, and those of others fall by 8.

**Versions read** (from GitHub, at fixed commits): pyCrossVA 1.01 (`63f5afc`), InterVA5 1.1.4 (`d984367`) with probbase v19, InSilicoVA 1.4.2 (`caf458e`), vacheck 0.0.3 (`4b651cd`), interva 1.0.0 (`3369063`), pyinsilicova 0.1.3 (`09d876d`), pyOpenVA 1.2 (`7b1c633`). On 23 December 2026 these were still the newest. Later versions may differ.

**The pyOpenVA that was released for download is 1.1.** It carries earlier versions: pyCrossVA 0.97 and pyinsilicova 0.1.0. Items IFC-173, IFC-217, IFC-087 and IFC-242 were run on that pyCrossVA too, and are the same there. So is, by reading, the seed. Two more things hold for 0.97, and for 0.98, which the newest source of pyOpenVA (1.2) names: the codes `DK` and `Ref`, in capitals, become “no”, and a woman of 20 to 34 whose age is only in `age_adult` isn’t placed in that age group.

The pages of pyOpenVA, vacheck, interva and pyinsilicova say that the team doesn’t have the resources to maintain them at present. This page may be useful to the people who go on using them.

<a id="conversion-pycrossva-to-interva5"></a>

## 1. Conversion: pyCrossVA to InterVA5

pyCrossVA maps hundreds of questions in several versions of the questionnaire, and nearly all of its rows read as I’d expect. I was less sure about the ones below.

<a id="f173"></a>

#### Durations in months beside limits in days (IFC-173)

In the v1.5 and v1.5.1 forms, five durations are calculated in months: pus from a foot ulcer (`Id10232`), a puffy face (`Id10248`), swelling (`Id10250`), difficulty in swallowing (`Id10262`) and yellow eyes or skin (`Id10266`). `2016WHOv151_to_InterVA5.csv` compares them with days (rows `i232a`, `i248a`, `i250a`, `i262a`, `i266a`). “At least 2 weeks” therefore needs 14 months. This is easy to miss, because the form’s own labels for the calculated values say “days”. In v1.5.2 and v1.5.3 the form calculates days, and the table fits.

- **What to look at:** `Id10232` and the other four. If “20 days” is stored as 0.67, this item applies to your data.
- **What you can do:** multiply the five columns by 30, and round to whole days, before the conversion.
- **Seen by:** ran. 2 months gives “no” for all five; the same data multiplied by 30 give “yes”.
- **A possible change:** read the parts (`_units`, `_a`, `_b`), which mean the same in every version. It may also help to tell WHO about the labels.

<a id="f217"></a>

#### Upper and lower case in answers (IFC-217)

“Yes” and “YES” don’t match “yes”, so the indicator becomes “no” (`mappings.py`, `StrMapCondition`). A plain export of the WHO forms writes “yes” and isn’t touched. The item concerns data prepared in other ways, or exported with labels. The package has a step that evens out the text, and `transform` leaves it switched off (`transform.py:239-241`).

- **What to look at:** the different ways “yes”, “no” and “don’t know” are written in your file.
- **What you can do:** put all answers in lower case, and remove spaces around them, before the conversion.
- **Seen by:** ran.
- **A possible change:** trim, and set case aside, before comparing.

<a id="f087"></a>

#### “Don’t know” (99) and “refused” (88) are read as numbers (IFC-087)

From v1.5 on, the form asks interviewers to enter 99 for “don’t know” and 88 for “refused” where the answer is a number. In `Id10303`, `Id10309`, `Id10319` and `Id10332`, a 99 gives `i303a` yes, `i309o` no, `i319a` no, `i319b` yes and `i332a` yes. The “yes” to `i332a` (labour longer than 24 hours) is graded A+ for obstructed labour, and `i303a` (period overdue by 4 weeks or more) A for abortion.

- **What to look at:** 99 and 88 in questions that ask for a number. In all, 34 indicators are concerned in v1.5 to v1.5.3, lengths of illness of newborns among them. In eight of the questions the form accepts every number up to 99, so a true 88 can’t be told from the code. v1.4.1 has 999 in three questions (`Id10106`, `Id10183`, `Id10184`) and 88 in one (`Id10367`).
- **What you can do:** empty these cells before the conversion.
- **Seen by:** ran. An empty cell gives “missing” for all five.
- **A possible change:** treat the form’s codes as missing before any comparison. The R package CrossVA already does so in nearly all of these questions.

<a id="f242"></a>

#### Follow-ups that were not asked are recorded as “no” (IFC-242)

When a row has a prerequisite and the screening indicator is 0, `CrossVA.process` writes 0 whatever the follow-up holds (`configuration.py:443-463`). A death with no cough gets “no” to a cough of less than 3 weeks and to one of 3 weeks or more. If the screening answer is missing, a “yes” to the follow-up isn’t carried over. For WHO 2016, 24 indicators work like this. For four of them the prerequisite is the woman’s sex, where “no” for a man is right. The other 20 are follow-ups: on fever, cough, severe abdominal pain, a swollen abdomen, a mass in the abdomen, a stiff neck, a painful neck, confusion and unconsciousness. All other follow-ups stay missing. This is by design, and it may well be what was wanted, since “no cough” does imply “no long cough”. The package’s readme says that a missing answer always stays missing, so I wasn’t sure about the case where the follow-up is empty.

- **When it matters:** in InSilicoVA, which counts a “no” as evidence. One “no cough” then counts three times. InterVA5 uses the “yes” answers, so its causes don’t change.
- **What you can do:** after the conversion, set these follow-ups to missing where the screening indicator is “no”.
- **Seen by:** ran. The size of the effect wasn’t measured.
- **A possible change:** write missing when the prerequisite is 0 or missing. If “no” was intended, I’d be glad to know the reason.

<a id="one-illness-can-be-both-short-and-long-ifc-244"></a>

#### One illness can be both short and long (IFC-244)

In v1.4.1 a length can be given in two parts. Each part is tested by itself, and the rows are joined by “or”. “2 days and 4 weeks” is both less than 3 weeks (`i120a`) and 3 weeks or more (`i120b`). In the example file of the R package CrossVA (`who141_odk_export.csv`), this happens to 11 of the 45 made-up deaths with consent. For `i120a` and `i120b` the data check then removes the shorter answer, which is usually the one to remove. The result can differ when only the sum passes the limit, such as “10 days and 2 weeks”.\
**Seen by:** ran. **A possible change:** add up the parts, then compare.

<a id="one-death-can-be-in-two-age-groups-or-in-none-ifc-241-ifc-245"></a>

#### One death can be in two age groups, or in none (IFC-241, IFC-245)

Each age column is read for itself. If the age from the dates and the age the respondent gave differ, both groups are “yes”. If the age is in a column the rows don’t read, the groups are missing, and a death with no age group is left out by both methods. A plain export of the WHO form asks for an age only when a date is unknown, so it has one age. Two ages come from adapted forms, merged files, or zeros written into unused columns.\
**What to look at:** deaths with a value in more than one of `ageInYears`, `age_adult`, `age_child_years`, `age_child_months`, `age_child_days` and `ageInDays`.\
**Seen by:** ran.\
**A possible change:** work out one age first.

<a id="answers-other-than-the-expected-one-are-read-as-no-ifc-246-ifc-247-ifc-249"></a>

#### Answers other than the expected one are read as “no” (IFC-246, IFC-247, IFC-249)

- “Doesn’t know”, “Refused to answer” and typing slips in the data become “no”. `dk`, `ref`, `DK`, `Ref` and empty are read as missing.
- “Undetermined” sex, which the form offers from v1.5 on, gives “no” for both sexes.
- A cell that holds a space becomes “no”.
- Several answers in one cell (“stridor grunting”, “face trunk”) match none of them, so all are “no”. This concerns the sounds of breathing, the place of a rash and the side of a paralysis (`Id10173`, `Id10235`, `Id10260`), where the form lets the interviewer tick more than one. For the paralysis “no” may be intended, since those indicators ask about one side or part only.

**What to look at:** any answer in your file that isn’t one of the form’s own codes.\
**Seen by:** ran. **A possible change:** trim; split answers at spaces; compare with the question’s own choices.

<a id="f237"></a>

#### WHO 2012: rows that may need another look (IFC-236 to IFC-240, IFC-093, IFC-094, IFC-097)

The WHO 2012 questionnaire was written before InterVA5, so there is no exact match for every question, and the authors of the table marked several rows as “not exact” or “unsure” themselves. In `2012WHO_to_InterVA5.csv`:

- `i148c` (fever of 2 weeks or more) is “yes” when 3B110A, *less* than 2 weeks, is “yes” (IFC-236).
- 3D460 asks whether the mother did *not* receive tetanus vaccine, and 3D270 whether the baby was *not* growing normally. `i393o` and `i408o` copy the answers, so both come out the other way round (IFC-237).
- `i418o` (any treatment) reads 3G170, an operation; WHO pairs it with 3G110 (IFC-238). `i347o` (born early) reads the section on newborns; 3C480 asks the mother’s question (IFC-097).
- One question about any bite or sting sets both bite indicators, `i086o` and `i087o`, because the form doesn’t tell them apart (IFC-093). Every assault is also recorded as “blunt force” (`i094o`), whatever was used (IFC-094).
- `i174o` takes “no severe chest pain” as “no chest pain”. The pairing is WHO’s own, and only the “no” is in question. `i227o` (sores or ulcers) and `i228o` (sores) read “any skin problem”, 3B530, which the table marks as “not exact”. 3B540 and 3B550 ask about ulcers and sores themselves (IFC-239).
- `i148a`, `i148b`, `i330o`, `i362o` and 13 others have no row, or half of one, although the form asks (IFC-236, IFC-237, IFC-240).

**When it matters:** for every WHO 2012 file converted with this table. In InterVA5 and InSilicoVA both, the length of a fever and the mother’s vaccine are evidence.\
**What you can do:** before the conversion, copy 3B110B into 3B110A, and exchange “yes” and “no” in 3D460 and 3D270. Leave “don’t know” as it is.\
**Seen by:** ran, for all but the last item, and read against the form and WHO’s comparison of the versions.\
**A possible change:** I’d be glad to share the rows as AVA has them.

<a id="identifiers-and-rows-ifc-218"></a>

#### Identifiers and rows (IFC-218)

The ID column is inserted by pandas index label, not by position (`transform.py:273-285`). If a table in Python was filtered or sorted first, IDs can move to other records, or become 0, without a message. A file given by its path isn’t touched.\
**What you can do:** call `reset_index(drop=True)` on the table before the conversion.\
**Seen by:** ran, and met in use.\
**A possible change:** insert by position.

<a id="children-of-49-to-59-months-can-be-without-an-age-group-ifc-160"></a>

#### Children of 49 to 59 months can be without an age group (IFC-160)

The `i022e` row for age in months covers 12 to 48, where 12 to 59 may be meant. It’s in seven mapping files. It matters only for children whose age was entered in months: both methods then leave the death out.\
**Seen by:** ran. **A possible change:** 12 to 59.

<a id="smaller-items-in-the-mapping"></a>

#### Smaller items in the mapping

| Item | What | A possible change |
|----|:---|:---|
| IFC-174 | In the v1.5.1 table `i235b` (rash on the trunk) looks for “abdomen”, which is the choice’s label and not its code, so it’s never “yes”. The v1.4.1 table has “trunk”. A rash “everywhere” gives “no” for face, trunk and limbs. The probbase treats these answers as excluding each other, so that may be intended. **What was meant?** | “trunk” |
| IFC-175 | Stridor counts as “wheezing or grunting” (`i173a`). CrossVA in R does the same, so it looks like a choice. **Is it one?** | Document it, or leave the row out |
| IFC-176 | “Born in the ninth month” (`i367a`) needs exactly 9 months, so 10 months reads as preterm. CrossVA in R takes 9 or more | 9 or more |
| IFC-177 | A fever of exactly 14 days is in two bands (`i148b`, `i148c`); so is diarrhoea of exactly 28 (`i182b`, `i182c`). The data check then keeps the longer band, so no result changes | Leave out the upper end of the lower band, as the 2022 tables do |
| IFC-178 | “Stopped suckling on the second day of life or later” (`i274a`) starts 2 days after birth, here and in CrossVA in R. A question of how days are counted: **what was intended?** | 1 or more, if the day of birth is day 1 |
| IFC-243 | A negative length of time, which mistyped dates can give, is “less than” any limit. A negative age counts as a death on the day of birth | Missing |
| IFC-248 | In the v1.4.1 table, severe abdominal pain of exactly 14 days, or 2 weeks, is neither short nor long (`i197b`: `gt`) | `ge` |

All seven were run.

<a id="the-data-check-datacheck5"></a>

## 2. The data check: `DataCheck5`

The data check brings together more than 1,300 rules about which answers can go together, which was a great deal of work. AVA’s check is built on the same rules. InSilicoVA calls the same function in InterVA5 (`InterVA5.clean.R`), so these items concern both methods, and vacheck follows it for Python.

<a id="f169"></a>

#### It can fill in or change answers (IFC-169)

A “yes” to a follow-up question replaces a “no” to the question above it, up whole chains (`:90-130`). On the 200 example deaths this turned 207 “no” answers and 28 missing answers into “yes”. There are 198 ask-if rules. When the two answers disagree, 172 of them replace the first answer and 17 leave both as they are (next item). In the other 9 another rule removes the follow-up first; seven of these are questions about newborns, when the person isn’t recorded as one. There is a good case for filling in: someone who describes a symptom in detail may well have had it.

- **When it matters:** when a follow-up is answered although the question above it is “no” or missing. A form on a telephone or tablet usually prevents this. Paper forms and adapted forms may not.
- **What to look at:** the log. In R, `InterVA5(…, write = TRUE, directory = …)` writes `errorlogV5.txt`, and `insilico(…, warning.write = TRUE)` writes `errorlog_insilico.txt`. pyOpenVA has a button to save it. Look for “updated in working information”.
- **Seen by:** ran, then found in the code.
- **In AVA:** no answer is filled in. Where the WHO form asks the second question only after a “yes” to the first, the follow-up is removed and the first answer kept. Where the form asks both (50 of the 198 rules), both answers stay as they are. This changes results. There are arguments for both, and I’d value other views.

<a id="the-value-a-rule-compares-with-ifc-034-ifc-171"></a>

#### The value a rule compares with (IFC-034, IFC-171)

The code works out the value for the question a rule names (`Ask.if.subst`), and then doesn’t use it (`:101-107`). In 19 of the 198 rules the comparison is then made with another value than I expected. In 2 of them another rule removes the follow-up first, which leaves the 17 above. An example: “delivered at home” (`i337b`) and “delivered at a health facility” (`i337a`) can both stay “yes”.\
**Seen by:** ran. **A possible change:** let a “yes” to a follow-up always correct the answer above it, and keep the present test for the others. In a copy this settled 12 of the 17, kept the rules that work now, and changed nothing in the 200 example deaths. The five that are left have “no” as their graded answer. Setting the question above in every case settles them too, but in all 200 example deaths it also turns one answer about health services (`i450o`) from “no” to “yes”.

<a id="the-result-can-depend-on-row-order-ifc-036-ifc-044-ifc-159-ifc-170"></a>

#### The result can depend on row order (IFC-036, IFC-044, IFC-159, IFC-170)

When two answers rule each other out, the one in the earlier row is removed. For a death with both a fall and a poisoning, the fall is set aside because of where it sits in the table. A person marked both male and female is analysed as female. The check makes exactly two passes, so longer chains may be only partly settled, and checking twice can change the answer. An order has to be chosen somewhere, and with consistent answers it makes no difference.\
**What to look at:** deaths with two kinds of injury, two sexes or two age groups.\
**Seen by:** ran. **In AVA:** both answers are removed, which gives the same result in any order. A death with two sexes or two age groups is left out, and listed.

<a id="newborn-questions-answered-for-older-deaths-ifc-035-ifc-165-ifc-172"></a>

#### Newborn questions answered for older deaths (IFC-035, IFC-165, IFC-172)

With InSilicoVA’s option on, the graded answer is cleared but the other is kept and counts as evidence, whereas I read the help as saying that everything that shouldn’t be asked is cleared (`:132-157`). A missing newborn indicator counts as “not a newborn”. A newborn answer can also fill in the question above it before being cleared itself. InterVA5’s results aren’t affected by the first two.\
**When it matters:** in InSilicoVA, when the 39 questions about newborns are recorded as “no”, and not as missing, for older people. In the example deaths they are. There the two CSMFs, with and without these answers, differ by 0.04 in total, which is less than between two seeds.\
**What you can do:** set them to missing for everyone who lived 28 days or more.\
**Seen by:** ran. **A possible change:** apply this rule first, and clear both answers.

<a id="interva5-and-its-probbase"></a>

## 3. InterVA5 and its probbase

The R package follows Peter Byass’s method closely, and its results are easy to reproduce: given the same checked answers, AVA’s probabilities for the package’s own 200 example deaths are the same. The probbase holds more than 21,000 judgements, on 353 questions and 61 causes. The items here are about particular cells, and about how results are reported.

<a id="f028"></a>

#### Delivery answers of women who died after delivery (IFC-028)

This item and the next two act on one another, and are best looked at together.

In v17 to v19, nine indicators (`i313o`–`i316o`, `i328o`–`i331o`, `i332a`) are not asked if `i312o` (“did she die during labour or delivery?”) is “no”. The rule makes good sense where that question is asked only of women who were pregnant at death, as in form v1.5.2: “no” then means that she had not delivered. Where it’s asked of every woman, “no” is also the answer for a woman who died after delivery. In a made-up case with heavy bleeding, the result was no cause at all. Without the rule it was obstetric haemorrhage, 98%.

- **When it matters:** with forms v1.4.1, v1.5 and v1.5.1, which ask `Id10312` of every woman. In v1.5.2 and v1.5.3 it’s asked of fewer women, and the question doesn’t arise after a delivery.
- **What to look at:** women with a delivery in the six weeks before death (`Id10314` or `Id10315`), “no” to `Id10312`, and no maternal cause.
- **What you can do:** for a woman who had delivered before she died, set `i312o` to missing before the run. After an abortion, leave it: see IFC-030 below.
- **Seen by:** ran.
- **A possible change:** apply the rule only when `i305o` (pregnant at death) is “yes”, or remove `i312oN` from the nine rows (v14 didn’t have it). It would need to go together with a change for the next two items: after an abortion with heavy bleeding, the rule also sets the bleeding aside, and so leads to the expected cause.

<a id="died-within-6-weeks-of-an-abortion-leads-to-died-during-an-abortion-ifc-029"></a>

#### “Died within 6 weeks of an abortion” leads to “died during an abortion” (IFC-029)

`i336o` names `i335oY` as its parent. In v14 it was `i334oY` (recent abortion). So the check records a “yes” to `i335o` that nobody gave. By itself this doesn’t change the cause. It can do so together with the next item.\
**Seen by:** ran. **A possible change:** go back to `i334oY`.

<a id="f030"></a>

#### Heavy bleeding and abortion (IFC-030)

`i329o` asks about excessive bleeding “after delivery or abortion”, and is graded N for abortion-related death, so a “yes” rules that cause out. A made-up death from an abortion with heavy bleeding was given as stroke, 71%. Where `i312o` is “no”, the rule in IFC-028 sets the bleeding aside first, and the result is abortion-related death, 100%.\
**When it matters:** where a recent abortion (`i334o`) and `i329o` are both “yes” and `i312o` isn’t “no”. That is mostly data from v1.5.2 and v1.5.3.\
**What you can do:** for these deaths, set `i329o` to missing before the run.\
**Seen by:** ran. **A possible change:** a new grade, or split the question as the 2022 probbase does. This needs expert judgement.\
**In AVA:** version 0.0.6 keeps InterVA5’s grades. Where an abortion is recorded and she did not die during labour or delivery, it sets the bleeding aside, as InterVA5’s own rule does, and three more answers about a delivery with it. It marks every other death the grades can affect.

<a id="one-answer-can-rule-out-nearly-every-cause-for-an-infant-ifc-223"></a>

#### One answer can rule out nearly every cause for an infant (IFC-223)

For infants of 1 to 11 months, a “yes” to `i368o` (complications late in pregnancy) leaves congenital malformation or nothing. A made-up infant with fever, cough and difficult breathing goes from pneumonia, 100%, to congenital malformation, 100%. If nothing is left, the death is reported as undetermined, without a message.\
**What to look at:** infants of 1 to 11 months with `i368o` “yes”.\
**What you can do:** set `i368o` to missing for that age, and compare.\
**Seen by:** ran. **In AVA:** these cells are graded E instead of N, and any death with every cause ruled out is reported as such.

<a id="pregnancy-status-for-men-and-older-women-ifc-008-ifc-009"></a>

#### Pregnancy status for men and older women (IFC-008, IFC-009)

Every answered indicator is recoded to 1 before the test for reproductive age (`InterVA5.R:316-322`), so a “no” to the questions on sex and age group passes too. All 65 women of 50 or over in the example data get “indeterminate” instead of “n/a”, and so do men where these questions are “no” and not missing. Causes are not affected.\
**Seen by:** ran. **A possible change:** test the “yes” answers, as InterVA2022 already does.

<a id="ties-can-be-decided-by-rounding-ifc-011"></a>

#### Ties can be decided by rounding (IFC-011)

Two causes often tie exactly, or one is exactly half the other, because the grades are round numbers. The last bit then decides which is reported, and it can differ between computers. This can concern about 6% of the example results.\
**What to look at:** second and third causes that appear in one run and not in another. The CSMFs hardly move.\
**Seen by:** ran. **A possible change:** compare with a small tolerance.

<a id="smaller-items"></a>

#### Smaller items

| Item | What | Seen by |
|----|:---|:---|
| IFC-007 | Columns are read by position; other names are replaced after a warning, so a reordered file can give other causes. **Please keep the package’s order of columns** | ran |
| IFC-015 | Deaths that cannot be coded are not in the result. They are listed in a log file, if `write = TRUE`. Comparing the number of deaths before and after shows whether there are any | ran |
| IFC-019 | The CSMF can count a fourth cause that the results for each death don’t show, when it ties with the third. This is rare: it doesn’t happen in the example deaths | ran |
| IFC-027 | One probbase cell is empty (`i220o`, convulsions, for the circumstance “culture”). No cause of death is affected. **Which grade was meant?** | ran |
| IFC-032 | Bleeding after delivery turns “no bleeding in pregnancy” (`i325o`) into “yes”. This fits the probbase’s wording, “during pregnancy or shortly after delivery”, and not the form’s, “while she was pregnant”. **What was `i325o` meant to ask?** AVA lets both answers stand | ran |
| IFC-033 | The short label of `i022n` says 30–49; the question and the band are 35–49 | read |

<a id="insilicova"></a>

## 4. InSilicoVA

InSilicoVA models all the deaths together and puts an interval on each CSMF, which was a real step forward for the field. On the 200 example deaths, AVA’s own sampler for the same model agrees with it. The items below concern particular kinds of data and large numbers of deaths.

<a id="f164"></a>

#### A level set to a midpoint (IFC-164)

InSilicoVA learns one probability, or level, for each grade, and keeps them in the experts’ order. When the interval between a level’s neighbours holds less than $`10^{-8}`$ of its distribution, the sampler sets the level to the midpoint (`MathUtil.java:27-33`, where a comment calls it the boundary case), without a message. On the 200 example deaths this happens to grade D in every one of 2,000 iterations: it sits at 0.00066, about a third of what the data support. Drawing it moves the CSMFs by a total variation of 0.077 to 0.086; HIV/AIDS goes from 0.131 to 0.095 (among the 188 deaths not from injury).

- **When it matters:** for a grade like D it depends on the answers. D wasn’t set in a set of 1,000 simulated deaths, and it was in two collections of real deaths. For the lowest grade, N, it usually happens in files of several hundred deaths, whether or not the answers follow the order, because the lower bound of 0.0001 is above the grade’s prior mean (IFC-163). That has almost no effect on the results.
- **What to look at:** the levels themselves. In R, `colMeans(fit$conditional.probs)` gives the average of each. If one is almost exactly halfway between its two neighbours, it has probably been set. On the example deaths D is 0.00066, halfway between D+ (0.00101) and D− (0.00031), and no other level is.
- **Seen by:** ran, then found in the code. The size comes from my own version of the sampler. A copy of the package with that one change gives about the same: HIV/AIDS goes from 0.13 to 0.10.
- **A possible change:** a message that names the levels. The midpoint seems to serve the model well, and I’d keep it. I tested drawing instead on two collections of real deaths with known causes. Single deaths were assigned about equally well. The CSMFs were less close in one, and there was little difference in the other.
- **What may lie behind it:** a feature of the model. Real answers don’t always follow the experts’ order of the low grades. Drawn within that order, D and D+ (and C and C+) become equal. The midpoint keeps them apart.
- **In AVA:** version 0.0.6 keeps the midpoint, and tells the user when it applies, and whether the answers are the reason.

<a id="f183"></a>

#### The CSMF sampler’s steps with many deaths (IFC-183)

All the CSMF parameters are proposed together with one fixed scale (`InsilicoSampler2.java:290-296`). The scale is a documented setting, `jump.scale`, and the program prints the proportion of proposals it accepts. With the default, about half of them are accepted for 200 deaths, and fewer as the number of deaths grows:

| Deaths | Proposals accepted | Smallest effective sample size, of 500 kept draws |
|---:|---:|---:|
| 200 | 52% | 4 to 8 |
| 1,000 | 17% | 10 to 23 |
| 10,000 | 2% | 1 to 3 |

- **When it matters:** for the intervals more than for the CSMFs. With few effective draws an interval can be too narrow, and the CSMF itself can depend on the seed.
- **What to look at:** the acceptance ratio printed at the end of the run, and two or three runs with different seeds. `csmf.diag()` compares several runs.
- **What you can do:** make the run longer (`Nsim`), and for thousands of deaths try a smaller `jump.scale`.
- **Seen by:** ran (default settings, 10,000 iterations, automatic lengthening off).
- **A possible change:** update one cause at a time. In a private copy this gave 330 effective draws in place of 14 to 23 for 1,000 and 2,500 made-up deaths, and the CSMFs and their spread agreed with an independent calculation. The model and the setting stay the same. Adapting the scale during burn-in helped only a little.

<a id="f258"></a>

#### The first cause in the list can stay near zero (IFC-258)

The sampler needs one cause as a fixed reference, and takes the first cause in the list that is possible (`InsilicoSampler2.java:288-341`). That cause starts with about 0.1% of the deaths, whatever the data. Its CSMF can rise only when all the others fall together, and with steps of a fixed size this is slow. The scaling in [the next item](#f056) then holds it back further, most of all in files where many causes are ruled out. This comes from how the sampler starts and moves. It isn’t part of the published model.

On about 4,100 real deaths in a national sample, InSilicoVA gives sepsis (non-obstetric) at most 0.03% of the deaths in each of five runs with different seeds. Its own probabilities for the same deaths support 0.7% (among the deaths not from injury). My own sampler, given the same answers, holds no cause near zero.

We then tested it on made-up deaths of which 0.5% to 10% were from sepsis, in files of 200 to 5,000. InSilicoVA reported 0.04% to 0.2% on average over the seeds, and under 0.4% in every run, whatever the true CSMF. With HIV/AIDS first in the list, sepsis came back to about 4% in a file with 5%, and HIV/AIDS became low instead. On the 200 example deaths, where no death points to sepsis, the two samplers agree.

- **When it matters:** when a few percent of the deaths are from the first cause. For WHO 2016 and WHO 2012 data that is sepsis (non-obstetric). In a file of newborns only it’s diarrhoeal diseases. When the model is trained on your own data, it’s the first cause in your table. A large CSMF can be affected too; I haven’t mapped by how much. InterVA5 isn’t concerned.

- **What to look at:** the reported CSMF beside the average of the deaths’ probabilities. For the other causes the two are close.

  ``` r
  csmf <- getCSMF(fit)[, "Mean"]
  prob  <- colMeans(getIndivProb(fit))[names(csmf)]
  round(cbind(csmf, prob), 4)["Sepsis (non-obstetric)", ]
  ```

  If `prob` is several times `csmf`, the CSMF is probably too low. The true CSMF can be higher than `prob` too, because the two pull each other down. The convergence test often doesn’t show this, because it looks at causes above 2%.

- **What you can do:** a longer run helps little. Comparing with InterVA5’s CSMF for the same cause is a useful check.

- **Seen by:** ran, then found in the code.

- **A possible change:** in `thetaBlockUpdate`, let the reference cause move like the others, together with the next item’s change. That is five changed lines, and the model stays the same, because only the differences between the causes matter. In a private copy it brought sepsis to 4.3% in a file with 5%, in runs of the default length. I’d be glad to share the patch. It would need to go together with a change for IFC-259 (in the smaller items below), which matters more once the first cause is free to move. Updating one cause at a time, the change suggested in [the item before this one](#f183), settles this item and the next one too. A message when a CSMF differs from the average of the deaths’ probabilities would help too.

<a id="f056"></a>

#### Impossible causes when the CSMFs are scaled (IFC-056)

Each cause that is impossible for the whole file adds 1 to the sums in one step (`InsilicoSampler2.java:300-318`), while another step leaves it out. This too holds back the first cause, and only that one: by a factor of about $`e/(e+K)`$ when its CSMF is small, where $`K`$ is the number of such causes after it in the list. With the default rules $`K`$ is 2 for a file with all ages and both sexes (a factor of 0.6), and 7 for adults only (0.3).\
**Seen by:** ran, on made-up counts. **A possible change:** leave them out in both.

<a id="with-datacheck-false-22-questions-are-read-the-other-way-round-ifc-184"></a>

#### With `datacheck = FALSE`, 22 questions are read the other way round (IFC-184)

For these the graded answer is “no”. The recoding is part of the data check, so turning the check off reverses them. The help strongly suggests leaving the check on, and a warning says that some indicators need negating. It could also name them: `i104o`, `i109o`, `i110o`, `i271o`, `i272o`, `i330o`, `i337a`, `i342o`, `i355a`, `i356o`, `i360a`, `i362o`, `i367a`, `i376o`, `i387o`, `i391o`, `i393o`, `i408o`, `i428o`, `i450o`, `i451o` and `i458o`. On 1,000 simulated deaths, CSMFs differed from the check-on run by a total variation of 0.46, and by 0.017 once the 22 were swapped by hand.\
**What you can do:** leave the check on, or exchange “yes” and “no” in these 22.\
**Seen by:** ran. **A possible change:** recode whether or not the check runs.

<a id="what-a-longer-run-carries-over-ifc-233"></a>

#### What a longer run carries over (IFC-233)

An automatic extension starts a new sampler with the same seed, and with the levels back at their starting values (`insilico_core.r:1605-1648`), so it uses the same random numbers again. The draws of the first run are set aside, so nothing is counted twice, and I’d expect the effect to be small.\
**Seen by:** read; one part ran. **A possible change:** carry on from the last state.

<a id="smaller-items-1"></a>

#### Smaller items

| Item | What | Seen by |
|----|:---|:---|
| IFC-057 | The “missing completely” warning may name other indicators than the ones meant: on the example deaths, 55 of the 76 indicators it names were not among those removed. The data are handled as they should be. Found by Jason Thomas: InSilicoVA issue 31 | ran |
| IFC-058 | `impossible.combination` is read the other way round when `exclude.impossible.cause = "none"`, and in `insilico.train()` | ran |
| IFC-162 | Deaths with no “yes” to a medical question are left out, as InterVA5 does. They are listed in the result’s `errors`, and a message could point there | ran |
| IFC-182 | A misspelt argument, such as `data.check = FALSE`, is accepted without a message | ran |
| IFC-234 | `datacheck = FALSE` with sub-populations stops, because a variable is not defined. Found by Jason Thomas, with a suggested change: InSilicoVA issue 29. `external.sep = FALSE` avoids it | ran |
| IFC-235 | A sub-population with only injury deaths is not in the result, and the next one may get its injury fractions, so that its CSMFs sum to 2 | ran |
| IFC-259 | A death whose answers rule out every cause is counted under the first cause in the list (`sampleY`). This arises only with `datacheck = FALSE`, with your own `impossible.combination`, with given causes (`known_labels`) or physicians’ codes that contradict the sex or age, or in extreme numerical cases. The effect is small today: 14 of 200 such deaths moved the first cause from 0.04% to 0.57% | ran |
| IFC-260 | `get.indiv()` doesn’t apply the impossible causes, because it expects them in two columns and the run keeps three. Most of the differences are below 0.001, but a made-up newborn had 0 for birth asphyxia in the run and 1 in `get.indiv()`. The run’s own probabilities are not affected | ran |
| IFC-279 | With physicians’ codes (`phy.code`), the first cause in the list is in none of the categories, not even “Unknown”, so no death can be given it. The loops in `initiateCatMap` start at 1, while the causes are counted from 0 | ran |

<a id="the-python-versions-and-pyopenva"></a>

### The Python versions and pyOpenVA

<a id="f062"></a>

#### The seed (IFC-062)

`sampler.cpp:142` declares a new generator with the same name as the one the draws use, so every run uses the default seed. It’s an easy thing to miss in C++, and the results are valid draws all the same.\
**When it matters:** if you run twice with different seeds to see how much chance is in the results. The two runs will always be the same, which says nothing about chance. The R package uses the seed you give it.\
**Seen by:** ran. **A possible change:** assign to the member instead.

<a id="smaller-items-2"></a>

#### Smaller items

| Item | What | Seen by |
|----|:---|:---|
| IFC-039 | vacheck’s test against R compares column names; it could compare the values too. In the cases tried, vacheck and R agreed | ran |
| IFC-064 | pyinsilicova: each impossible cause adds 1 to the CSMF total, so the rest sum to a little less than 1 (by 0.2% to 0.7% in the example deaths) | ran |
| IFC-278 | pyinsilicova: the lowest grade, N, is never drawn, so its probability stays at 0. A “yes” to a question graded N for a cause then rules that cause out, where the R package makes it very unlikely. Among 104 made-up deaths, 4 got another top cause for this reason; among 1,000 with more consistent answers, none did. The loop in `sampler.cpp:653` stops one level early | ran |
| IFC-074 | interva: when a death has three causes and the third is at least half the first, the CSMF usually counts the third as “undetermined”, and R counts it. The same holds for a second cause at exactly half the first | ran |
| IFC-079 | interva: `get_indiv_prob(top=0)` stops if the first record was left out by the check | ran |
| IFC-081 | interva: `get_indiv_cod()` without the rule and without probabilities repeats the first cause as the second. pyOpenVA’s saved files don’t use it | ran |
| IFC-132 | pyOpenVA: the Jump Scale setting is not passed on, so it has no effect | ran |
| IFC-138 | pyOpenVA: one setting is defined only when automatic lengthening is on. In the app it always is, so no user meets this | ran |

<a id="design-choices"></a>

## 5. Design choices

These are choices, and several are documented in the packages’ help with their reasons. AVA 0.0.6 keeps nearly all of them, because changing them would change the method. They can matter when you read results.

- The prior on the levels is strong, and grows with the data (IFC-157). Its strength is $`\lfloor 1.5 N \rfloor`$ times the median number of probbase cells per grade: 68,808 for the 200 example deaths. The data therefore move the levels little, however many deaths there are, and the results stay close to the experts’ judgement. The paper describes the levels as learned. The help says that the default was set by experience, and `levels.strength` changes it.
- The prior means are 0.99 times the published table (IFC-167), and the first of the two Beta parameters is the one reported.
- The floor of 0.0001 is above the prior means of grades N and E (IFC-163), and just above that of D− (0.99 × 0.0001). It’s the documented default of `trunc.min`.
- Any injury answer decides the cause (IFC-158). A stroke after an earlier fall is counted as an injury death. The help describes this and recommends it, and `external.sep = FALSE` turns it off.
- A sub-population’s defining answers still count as symptoms (IFC-156). This concerns groups made from the answers, such as age or sex. Groups by place or year aren’t affected.
- About a quarter of the consistency rules go beyond the WHO 2016 form (IFC-230). By my reading, about 315 of the 1,317 ask for more than the form does, and 25 more match the form at some ages only.
- pyOpenVA asks for at least 100 deaths before it runs InSilicoVA (IFC-127), and says why on the screen. AVA warns below 100 and stops below 20.
- Some expert grades might be worth revisiting (IFC-150 to IFC-155). These are questions for clinicians, more than for programmers:
  - “never cried”, “never moved” and “never breathed” are graded A or A− for a stillbirth, and not “always” (IFC-150);
  - breast cancer is graded as impossible for men, and the check sets a man’s two breast symptoms aside (IFC-151);
  - ten questions on health services have the same grade for every cause (IFC-152), and 99 cells say “always” (IFC-153). InterVA5 isn’t affected by the first. Both matter more to a method that also reads the “no” answers;
  - follow-up questions are sometimes graded higher than the question they follow (IFC-154), in about 12% of the cells of such pairs;
  - the grades of answers that exclude each other, such as age groups, don’t add up to one (IFC-155).

<a id="six"></a>

## 6. Items from a last check

These came up from 23 to 25 December 2026, while the items above were being checked once more and the packages were read again. I’ve had less time to think about them. Items about training data, PHMRC files, Tariff and nbc4va aren’t here, because AVA 0.0.6 has none of these. They will be offered to the packages as issues.

| Item | What | What you can do |
|:---|:---|:---|
| IFC-103 | **openVA (R):** `codeVA` reads an empty cell in WHO 2016 data as “no”. That is right for WHO 2012 data in openVA’s own coding, and it may come from there. `InterVA5()` reads the same cell as missing. With the 22 questions listed under IFC-184 left empty in 30 of the example deaths, the two gave another top cause for 3 of them. Files that write “.” or “-” aren’t touched | Write “.” in the empty cells |
| IFC-109 | **openVA (R):** `getTopCOD(…, interVA.rule = FALSE)` names the first cause in the list, sepsis, for a death with no possible cause, and so does the default rule when `n` is above 3. Otherwise the same death is “Undetermined” | Look for a likelihood of 0 |
| IFC-101 | **CrossVA (R):** 99 and 88 are set to missing in nearly all questions that ask for a number. Seven rows still read them as numbers and give “yes”: `i221b`, `i234b`, `i319b` and `i394b`, and for newborns `i120b`, `i148c` and `i161a` | Empty these cells before the conversion, in the calculated fields too |
| IFC-173 | **CrossVA (R):** The five durations of [the first item](#f173) are compared with days here too, for v1.5 and v1.5.1 | Multiply the five columns by 30, and round to whole days |
| IFC-174 | **CrossVA (R):** A rash on the trunk is always “no” (`i235b`), because “abdomen\|trunk” is compared as fixed text | Set `i235b` to “yes” where `Id10235` contains `trunk` |
| IFC-249 | **CrossVA (R):** When a rash is in more than one place, only the last place ticked is recorded | Look at `Id10235`, and set `i235a` to `i235c` from it |
| IFC-264 | **interva:** `get_indiv_prob()` and `get_indiv_cod()` can give the second and third causes the name of another cause. The probabilities are right. In 50 example deaths, 6 of 9 second causes had another name. The files pyOpenVA saves aren’t touched | Use `CAUSE1` to `CAUSE3` in `results["VA5"]` |
| IFC-265 | **interva:** If the data check left a death out, the same two functions can put later deaths beside another death’s ID | As for IFC-264 |
| IFC-266 | **pyCrossVA:** From v1.5.2 on, and in the WHO 2022 form, `Id10173` holds “yes” for an adult who wheezed, and the rows look for “wheezing”, so `i173a` is “no”. In CrossVA (R) it is left missing | Write “wheezing” in `Id10173` where `Id10173_a` is “yes” |
| IFC-268 | **pyCrossVA:** The columns of the WHO 2012 output are in another order than `InterVA5()` in R expects, so that function stops with a message. The WHO 2016 tables for InterVA4 have another order than `InterVA()` expects too | Put the columns in the order of the example data, `RandomVA5` |
| IFC-269 | **pyCrossVA:** With form v1.4.1, a child’s age entered as more than 59 months or more than 365 days gives no age group, so both methods leave the death out | Write the age in years in `ageInYears`, and empty the age in months or days |
| IFC-270 | **pyCrossVA:** The WHO 2012 table reads the words “yes” and “no”. Answers written as 1, 0 and 9, the codes in WHO’s 2012 standard, all become “no” | Replace 1, 0 and 9 with “yes”, “no” and “dk” |
| IFC-330 | **CrossVA (R):** For v1.4.1 and 2014 forms, a newborn’s day of death is taken from the dates for day 0 only, and minutes count five times. With v1.4.1, an infant whose age is given in months, without dates, gets no age group. Both methods leave a death without an age group out | Check `i022e` to `i022k` after the conversion, and set them from the age or the dates |
| IFC-331 | **CrossVA (R):** For 2014 forms, three questions are never “yes”, because the answers are compared with “y”: `i086o` (snake or insect), `i098o` (accident) and `i315o` (died within 6 weeks of childbirth) | Set the three from `id3E400`, `id3E330` and `id3C212` |
| IFC-332 | **CrossVA (R):** With paralysis in two places, or “don’t know”, all of `i260a` to `i260g` are “no” | Look at `Id10260` |
| IFC-333 | **CrossVA (R):** With v1.5.1, a newborn’s loose stools (`Id10184_a`) and a mother’s death given in weeks (`Id10359_a`) aren’t read, so `i184a` and `i358a` are missing | Set the two from these questions |
| IFC-334 | **CrossVA (R):** With v1.5.1, a death 2 days after birth is in the group 24 to 48 hours by the dates, and after 48 hours by the question on age. It may be intended | Use one of the two for the whole file |
| IFC-337 | **openVA (R):** `codeVA(model = "InSilicoVA")` called inside a function of your own stops, or takes an object with the same name from the workspace | Call it outside a function, or through `do.call()` with the data themselves |
| IFC-349 | **InterVA5 (R):** `getTopSymptoms(IDs = )` finds the answers by the ID, and the causes by position, so the causes shown can be another death’s | Call it without `IDs`, and pick the death from the result |
| IFC-350 | **InterVA5 (R):** The plot for one death, `InterVA5.plot()`, shows the six circumstance categories among the causes, so each cause appears at about half its probability | Read the probabilities from the result |
| IFC-352, IFC-377 | **InterVA4 and InterVA5 (R):** Numeric IDs come back padded with spaces, and long ones rounded, so 20230100000001 and 20230100000002 are the same. `codeVA()` prevents this for InterVA5 | Turn the IDs into text first: `as.character()`, or `format(…, scientific = FALSE, trim = TRUE)` for long ones |
| IFC-362 | **InSilicoVA (R):** With your own table of numbers (`CondProbNum`) and the default `external.sep = TRUE`, the CSMF of every injury is `NaN` | `external.sep = FALSE` |
| IFC-363 | **InSilicoVA (R):** Columns are matched by name, except when the table has exactly the expected number of them. Then they are taken by position, and another order changes the answers | Put the columns in the order of `RandomVA5`, or add one more column |
| IFC-364 | **InSilicoVA (R):** Deaths without a sub-population are counted in the first one, without a message | Give them a group of their own, such as “unknown” |
| IFC-365 | **InSilicoVA (R):** `summary(fit, id = 40)` shows the death in row 40, which may not be the one with the ID 40 | `summary(fit, id = "40")` |
| IFC-373 | **InSilicoVA (R):** `get.indiv()` doesn’t apply causes given in `known_labels`. The run’s own probabilities do | Use the run’s probabilities for these deaths |

All were run, on made-up answers.

<a id="comments"></a>

## Comments and other readings

So far this page is one person’s reading. The place to discuss an item is its package’s own repository on GitHub, where I’ll offer the items as issues: [InSilicoVA](https://github.com/verbal-autopsy-software/InSilicoVA/issues), [InterVA5](https://github.com/verbal-autopsy-software/InterVA5/issues), [openVA](https://github.com/verbal-autopsy-software/openVA/issues), [pyCrossVA](https://github.com/verbal-autopsy-software/pyCrossVA/issues), [CrossVA](https://github.com/verbal-autopsy-software/CrossVA/issues), [vacheck](https://github.com/verbal-autopsy-software/vacheck/issues), [interva](https://github.com/verbal-autopsy-software/interva/issues), [pyinsilicova](https://github.com/verbal-autopsy-software/pyinsilicova/issues) and [pyOpenVA](https://github.com/verbal-autopsy-software/pyopenva_GUI/issues). Jason Thomas had already put two of them there, IFC-057 and IFC-234.

If you use, wrote or teach this software, please say there:

- Is the item as I describe it, or was it intended? Section 5 lists what I took to be design choices.
- Is a place, a number or a condition not exact?
- Have you met it in your data, or looked for it and not found it?
- Does the possible change look right, or is there a better one?

You can also write to <issue@verbalautopsy.org>. It’s enough to name the item by its number. This page will follow what is settled in the issues.

AVA is new, and there will be items for consideration in it too. Please report them at the same address or as an issue in [AVA’s repository](https://github.com/verbalautopsy/applyverbalautopsy/issues).

**Changes to this page.** 24 December 2026: first version. 25 December 2026: items IFC-330 to IFC-377 in section 6, and corrections to IFC-034, IFC-087, IFC-101, IFC-165, IFC-183 and IFC-236.

How AVA itself works, and where it does something else, is described in [How AVA works](how-ava-works.md).
