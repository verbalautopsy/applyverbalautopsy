AVA turns verbal autopsy interviews into causes of death, with the InterVA5 and InSilicoVA methods. It is a single program that needs no R, Java or Python and no internet connection. Your data stay on your computer.

This version replaces 0.0.4, the first version of the program, and gives the same results. Only its texts about the comparison with the R versions have changed. Versions 0.0.1 to 0.0.3 were AVA's packages for Rust, Python and R, which score how well a method assigns causes of death.

| Your computer | Download |
|---|---|
| Mac with Apple silicon (M1 or later), macOS 11 or later | `AVA-0.0.5-macos-arm64.dmg` |
| Mac with an Intel processor, macOS 11 or later | `AVA-0.0.5-macos-x86_64.dmg` |
| Windows 10 or 11, 64-bit | `AVA-0.0.5-windows-x86_64-setup.exe`, or the `.zip`, which needs no installation |
| Linux, 64-bit, from 2019 or later | `AVA-0.0.5-linux-x86_64.AppImage`, or the `.tar.gz` |

### Installing

On Windows, this version is not signed, so Windows shows "Windows protected your PC". Click **More info**, then **Run anyway**. A computer with Smart App Control turned on blocks AVA, and there is no way to make an exception.

The Windows version has not been tried by hand yet. GitHub's computers installed it, ran both methods, opened the window with the built-in example and removed the program again without a problem, but nobody has used it on a Windows 10 or 11 computer. If something isn't as it should be, please [tell us](https://github.com/verbalautopsy/applyverbalautopsy/issues) or write to issue@verbalautopsy.org.

On Linux, make the AppImage executable first: `chmod +x AVA-0.0.5-linux-x86_64.AppImage`.

`SHA256SUMS` lists the code of every file, to check a download against. `gh attestation verify <file> -R verbalautopsy/applyverbalautopsy` shows that GitHub built it from this source.

If you are new to AVA, open it and choose **Start: From a file to causes of death with InterVA5**.

### Compared with the R versions

AVA is much faster. For 10,000 made-up interviews on the same computer (Apple M4 Max, the middle of three runs), InterVA5 took 0.4 seconds on one core, from the file to the saved results, and R's InterVA5 took 20 minutes. InSilicoVA took 17 seconds on one core or 2.6 on all of them, and R's InSilicoVA took 24 minutes.

We also compared the two on deaths whose causes were assigned from hospital records or by physicians. AVA's most probable cause was the assigned one somewhat more often for adults in hospital (by 2 to 3 deaths in 100), and slightly less often in a national sample (by less than 1 in 100). For the cause-specific mortality fractions (CSMFs), the two were about equally accurate. [The full comparison](https://verbalautopsy.org/comparison.html) is on AVA's website. While AVA was being developed, these same deaths helped to decide some of its details. That may make AVA look a little better here than it would with new data, so the comparison should be repeated with deaths that played no part in its development.

Results differ from pyOpenVA's and R's, because AVA converts and checks the interviews in a somewhat different way. On the built-in example, about 1 death in 25 gets another most probable cause than in pyOpenVA with InterVA5, and about 1 in 10 with InSilicoVA. Most of that comes from the data check: when two answers contradict each other, the existing check can fill in or change one of them, and AVA's only removes answers. There are arguments for both. [How AVA works](https://github.com/verbalautopsy/applyverbalautopsy/blob/main/docs/how-ava-works.md) lists every difference, and is inside AVA too. What came up in the existing packages is in [Items for consideration in the openVA software](https://github.com/verbalautopsy/applyverbalautopsy/blob/main/docs/items-for-consideration.md).

### Not in this version

- Running InterVA5 and InSilicoVA from Python or R. That comes in the next release.
- Reading WHO 2022 interviews. That comes after it.
- Renaming headings in the program. AVA reads the column names in your file, and you can match any that differ.
- Reading the plots, tables and buttons drawn in the window with every screen reader. Every plot can be saved as a table.

### Thanks

AVA builds on InterVA, by Peter Byass and colleagues; on InSilicoVA, by Tyler McCormick, Zehang Richard Li, Clara Calvert, Amelia Crampin, Kathleen Kahn and Samuel Clark; on the openVA Team's R and Python packages and pyOpenVA, whose functions it is modelled on; and on the World Health Organization's questionnaires. The About page and `NOTICE` name the authors. They are not responsible for AVA.
