<!-- benchmark: made by bench/readme.py of the branch benchmark -->
## 🏁 How fast is it?

<p>Measured on GitHub's machines beside dua, gdu, pdu, dust, czkawka and fclones, all on the same folders.</p>
<table>
<thead><tr><th></th><th>Fastest</th><th>Biggest lead</th></tr></thead>
<tbody>
<tr><td>🪟 <b>Windows</b></td><td><b>6 of 8</b></td><td><b>10.1×</b> as fast as the next: many folders, first read</td></tr>
<tr><td>🐧 <b>Linux</b></td><td><b>7 of 8</b></td><td><b>1.5×</b> as fast as the next: large duplicates, read before</td></tr>
<tr><td>🍎 <b>macOS</b></td><td><b>7 of 8</b></td><td><b>2.8×</b> as fast as the next: large duplicates, read before</td></tr>
</tbody>
</table>
<details open>
<summary>🪟 <b>Windows</b> · fastest in 6 of 8</summary>
<h4>⏱️ Scan a folder</h4>
<table><thead><tr><th></th><th>Many folders<br><small>read before</small></th><th>Many folders<br><small>first read</small></th><th>Many files<br><small>read before</small></th><th>Many files<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>287&nbsp;ms</b></td><td align="right"><b>4.17&nbsp;s</b></td><td align="right"><b>52&nbsp;ms</b></td><td align="right"><b>133&nbsp;ms</b></td></tr>
<tr><td><b>Diskghost <code>--mft</code></b></td><td align="right"><b>511&nbsp;ms</b></td><td align="right">🥇 <b>410&nbsp;ms</b></td><td align="right"><b>431&nbsp;ms</b></td><td align="right"><b>345&nbsp;ms</b></td></tr>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right"><b>1.66&nbsp;s</b></td><td align="right"><b>8.15&nbsp;s</b></td><td align="right"><b>1.04&nbsp;s</b></td><td align="right"><b>3.87&nbsp;s</b></td></tr>
<tr><td>dua</td><td align="right">377&nbsp;ms</td><td align="right">4.12&nbsp;s</td><td align="right">🥇 <b>49&nbsp;ms</b></td><td align="right">🥇 <b>123&nbsp;ms</b></td></tr>
<tr><td>gdu</td><td align="right">493&nbsp;ms</td><td align="right">4.33&nbsp;s</td><td align="right">96&nbsp;ms</td><td align="right">171&nbsp;ms</td></tr>
<tr><td>pdu</td><td align="right">2.24&nbsp;s</td><td align="right">8.69&nbsp;s</td><td align="right">1.35&nbsp;s</td><td align="right">4.76&nbsp;s</td></tr>
<tr><td>dust</td><td align="right">2.44&nbsp;s</td><td align="right">8.47&nbsp;s</td><td align="right">1.46&nbsp;s</td><td align="right">4.82&nbsp;s</td></tr></tbody></table>
<h4>⏱️ Find duplicates</h4>
<table><thead><tr><th></th><th>Many small<br><small>read before</small></th><th>Many small<br><small>first read</small></th><th>Few large<br><small>read before</small></th><th>Few large<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>620&nbsp;ms</b></td><td align="right">🥇 <b>5.62&nbsp;s</b></td><td align="right">🥇 <b>227&nbsp;ms</b></td><td align="right">🥇 <b>3.10&nbsp;s</b></td></tr>
<tr><td>czkawka</td><td align="right">805&nbsp;ms</td><td align="right">8.60&nbsp;s</td><td align="right">334&nbsp;ms</td><td align="right">3.15&nbsp;s</td></tr>
<tr><td>fclones</td><td align="right">1.29&nbsp;s</td><td align="right">6.64&nbsp;s</td><td align="right">298&nbsp;ms</td><td align="right">6.35&nbsp;s</td></tr></tbody></table>
<h4>🧠 Most memory at once</h4>
<table><thead><tr><th></th><th>Many folders</th><th>Many files</th></tr></thead><tbody>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right"><b>16&nbsp;MB</b></td><td align="right"><b>15&nbsp;MB</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right"><b>26&nbsp;MB</b></td><td align="right"><b>20&nbsp;MB</b></td></tr>
<tr><td><b>Diskghost <code>--mft</code></b></td><td align="right"><b>108&nbsp;MB</b></td><td align="right"><b>109&nbsp;MB</b></td></tr>
<tr><td>pdu</td><td align="right">🥇 <b>5&nbsp;MB</b></td><td align="right">🥇 <b>5&nbsp;MB</b></td></tr>
<tr><td>dua</td><td align="right">18&nbsp;MB</td><td align="right">14&nbsp;MB</td></tr>
<tr><td>gdu</td><td align="right">19&nbsp;MB</td><td align="right">24&nbsp;MB</td></tr>
<tr><td>dust</td><td align="right">50&nbsp;MB</td><td align="right">24&nbsp;MB</td></tr></tbody></table>
<table><thead><tr><th></th><th>Many small<br><small>duplicates</small></th><th>Few large<br><small>duplicates</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right"><b>23&nbsp;MB</b></td><td align="right">🥇 <b>10&nbsp;MB</b></td></tr>
<tr><td>fclones</td><td align="right">🥇 <b>19&nbsp;MB</b></td><td align="right">10&nbsp;MB</td></tr>
<tr><td>czkawka</td><td align="right">28&nbsp;MB</td><td align="right">21&nbsp;MB</td></tr></tbody></table>
<p><sub>AMD EPYC 7763 64-Core Processor, 4 cores, 16 GB, Microsoft Windows Server 2025 Datacenter 10.0.26100.<br>diskghost 0.16.0, dust 1.2.8, dua 3.2.0, gdu 6.0.0, pdu 0.24.1, czkawka 12.0.2, fclones 0.35.0.</sub></p>
</details>
<details>
<summary>🐧 <b>Linux</b> · fastest in 7 of 8</summary>
<h4>⏱️ Scan a folder</h4>
<table><thead><tr><th></th><th>Many folders<br><small>read before</small></th><th>Many folders<br><small>first read</small></th><th>Many files<br><small>read before</small></th><th>Many files<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right">🥇 <b>120&nbsp;ms</b></td><td align="right">🥇 <b>453&nbsp;ms</b></td><td align="right">🥇 <b>55&nbsp;ms</b></td><td align="right">🥇 <b>231&nbsp;ms</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right"><b>177&nbsp;ms</b></td><td align="right"><b>496&nbsp;ms</b></td><td align="right"><b>74&nbsp;ms</b></td><td align="right">🥇 <b>239&nbsp;ms</b></td></tr>
<tr><td>pdu</td><td align="right">158&nbsp;ms</td><td align="right">772&nbsp;ms</td><td align="right">69&nbsp;ms</td><td align="right">🥇 <b>241&nbsp;ms</b></td></tr>
<tr><td>gdu</td><td align="right">143&nbsp;ms</td><td align="right">595&nbsp;ms</td><td align="right">81&nbsp;ms</td><td align="right">252&nbsp;ms</td></tr>
<tr><td>dust</td><td align="right">206&nbsp;ms</td><td align="right">805&nbsp;ms</td><td align="right">88&nbsp;ms</td><td align="right">271&nbsp;ms</td></tr>
<tr><td>dua</td><td align="right">273&nbsp;ms</td><td align="right">811&nbsp;ms</td><td align="right">137&nbsp;ms</td><td align="right">288&nbsp;ms</td></tr></tbody></table>
<h4>⏱️ Find duplicates</h4>
<table><thead><tr><th></th><th>Many small<br><small>read before</small></th><th>Many small<br><small>first read</small></th><th>Few large<br><small>read before</small></th><th>Few large<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>181&nbsp;ms</b></td><td align="right">🥇 <b>1.04&nbsp;s</b></td><td align="right">🥇 <b>120&nbsp;ms</b></td><td align="right"><b>3.25&nbsp;s</b></td></tr>
<tr><td>fclones</td><td align="right">248&nbsp;ms</td><td align="right">1.53&nbsp;s</td><td align="right">185&nbsp;ms</td><td align="right">🥇 <b>3.23&nbsp;s</b></td></tr>
<tr><td>czkawka</td><td align="right">207&nbsp;ms</td><td align="right">1.75&nbsp;s</td><td align="right">242&nbsp;ms</td><td align="right">3.29&nbsp;s</td></tr></tbody></table>
<h4>🧠 Most memory at once</h4>
<table><thead><tr><th></th><th>Many folders</th><th>Many files</th></tr></thead><tbody>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right"><b>5&nbsp;MB</b></td><td align="right"><b>8&nbsp;MB</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right"><b>47&nbsp;MB</b></td><td align="right"><b>15&nbsp;MB</b></td></tr>
<tr><td>dua</td><td align="right">🥇 <b>4&nbsp;MB</b></td><td align="right">4&nbsp;MB</td></tr>
<tr><td>pdu</td><td align="right">4&nbsp;MB</td><td align="right">🥇 <b>4&nbsp;MB</b></td></tr>
<tr><td>gdu</td><td align="right">21&nbsp;MB</td><td align="right">20&nbsp;MB</td></tr>
<tr><td>dust</td><td align="right">54&nbsp;MB</td><td align="right">24&nbsp;MB</td></tr></tbody></table>
<table><thead><tr><th></th><th>Many small<br><small>duplicates</small></th><th>Few large<br><small>duplicates</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right"><b>19&nbsp;MB</b></td><td align="right">🥇 <b>6&nbsp;MB</b></td></tr>
<tr><td>fclones</td><td align="right">🥇 <b>15&nbsp;MB</b></td><td align="right">7&nbsp;MB</td></tr>
<tr><td>czkawka</td><td align="right">21&nbsp;MB</td><td align="right">18&nbsp;MB</td></tr></tbody></table>
<p><sub>AMD EPYC 9V74 80-Core Processor, 4 cores, 16 GB, Ubuntu 26.04.1 LTS, Linux 7.0.0-1024-azure.<br>diskghost 0.16.0, dust 1.2.8, dua 3.2.0, gdu 6.0.0, pdu 0.24.1, czkawka 12.0.2, fclones 0.35.0.</sub></p>
</details>
<details>
<summary>🍎 <b>macOS</b> · fastest in 7 of 8</summary>
<h4>⏱️ Scan a folder</h4>
<table><thead><tr><th></th><th>Many folders<br><small>read before</small></th><th>Many folders<br><small>first read</small></th><th>Many files<br><small>read before</small></th><th>Many files<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right">🥇 <b>342&nbsp;ms</b></td><td align="right"><b>420&nbsp;ms</b></td><td align="right">🥇 <b>49&nbsp;ms</b></td><td align="right">🥇 <b>50&nbsp;ms</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>333&nbsp;ms</b></td><td align="right"><b>337&nbsp;ms</b></td><td align="right"><b>59&nbsp;ms</b></td><td align="right"><b>63&nbsp;ms</b></td></tr>
<tr><td>dua</td><td align="right">🥇 <b>327&nbsp;ms</b></td><td align="right">🥇 <b>283&nbsp;ms</b></td><td align="right">53&nbsp;ms</td><td align="right">58&nbsp;ms</td></tr>
<tr><td>gdu</td><td align="right">433&nbsp;ms</td><td align="right">463&nbsp;ms</td><td align="right">72&nbsp;ms</td><td align="right">77&nbsp;ms</td></tr>
<tr><td>dust</td><td align="right">730&nbsp;ms</td><td align="right">806&nbsp;ms</td><td align="right">95&nbsp;ms</td><td align="right">99&nbsp;ms</td></tr>
<tr><td>pdu</td><td align="right">1.25&nbsp;s</td><td align="right">1.49&nbsp;s</td><td align="right">366&nbsp;ms</td><td align="right">482&nbsp;ms</td></tr></tbody></table>
<h4>⏱️ Find duplicates</h4>
<table><thead><tr><th></th><th>Many small<br><small>read before</small></th><th>Many small<br><small>first read</small></th><th>Few large<br><small>read before</small></th><th>Few large<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>358&nbsp;ms</b></td><td align="right">🥇 <b>1.11&nbsp;s</b></td><td align="right">🥇 <b>380&nbsp;ms</b></td><td align="right">🥇 <b>823&nbsp;ms</b></td></tr>
<tr><td>czkawka</td><td align="right">605&nbsp;ms</td><td align="right">1.72&nbsp;s</td><td align="right">1.07&nbsp;s</td><td align="right">1.58&nbsp;s</td></tr></tbody></table>
<p><sub>fclones has no download for macOS.</sub></p>
<h4>🧠 Most memory at once</h4>
<table><thead><tr><th></th><th>Many folders</th><th>Many files</th></tr></thead><tbody>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right"><b>8&nbsp;MB</b></td><td align="right"><b>10&nbsp;MB</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right"><b>18&nbsp;MB</b></td><td align="right"><b>19&nbsp;MB</b></td></tr>
<tr><td>pdu</td><td align="right">🥇 <b>6&nbsp;MB</b></td><td align="right">🥇 <b>6&nbsp;MB</b></td></tr>
<tr><td>dua</td><td align="right">9&nbsp;MB</td><td align="right">9&nbsp;MB</td></tr>
<tr><td>gdu</td><td align="right">23&nbsp;MB</td><td align="right">25&nbsp;MB</td></tr>
<tr><td>dust</td><td align="right">61&nbsp;MB</td><td align="right">28&nbsp;MB</td></tr></tbody></table>
<table><thead><tr><th></th><th>Many small<br><small>duplicates</small></th><th>Few large<br><small>duplicates</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>27&nbsp;MB</b></td><td align="right">🥇 <b>9&nbsp;MB</b></td></tr>
<tr><td>czkawka</td><td align="right">28&nbsp;MB</td><td align="right">17&nbsp;MB</td></tr></tbody></table>
<p><sub>Apple M1 (Virtual), 3 cores, 7 GB, macOS 26.7.3.<br>diskghost 0.16.0, dust 1.2.8, dua 3.2.0, gdu 6.0.0, pdu 0.24.1, czkawka 12.0.2.</sub></p>
</details>
<p><sub>🥇 is the best, and whoever is within its spread. <i>First read</i>: the folder comes from the drive. <i>Read before</i>: the system still has it in memory. <code>--mft</code> needs administrator rights.</sub></p>
<p><a href="https://github.com/kingchenc/diskghost/tree/benchmark">All results, charts and older runs →</a></p>
<!-- benchmark: end -->
