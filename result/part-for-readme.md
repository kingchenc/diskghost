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
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>287 ms</b></td><td align="right"><b>4.17 s</b></td><td align="right"><b>52 ms</b></td><td align="right"><b>133 ms</b></td></tr>
<tr><td><b>Diskghost <code>--mft</code></b></td><td align="right"><b>511 ms</b></td><td align="right">🥇 <b>410 ms</b></td><td align="right"><b>431 ms</b></td><td align="right"><b>345 ms</b></td></tr>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right"><b>1.66 s</b></td><td align="right"><b>8.15 s</b></td><td align="right"><b>1.04 s</b></td><td align="right"><b>3.87 s</b></td></tr>
<tr><td>dua</td><td align="right">377 ms</td><td align="right">4.12 s</td><td align="right">🥇 <b>49 ms</b></td><td align="right">🥇 <b>123 ms</b></td></tr>
<tr><td>gdu</td><td align="right">493 ms</td><td align="right">4.33 s</td><td align="right">96 ms</td><td align="right">171 ms</td></tr>
<tr><td>pdu</td><td align="right">2.24 s</td><td align="right">8.69 s</td><td align="right">1.35 s</td><td align="right">4.76 s</td></tr>
<tr><td>dust</td><td align="right">2.44 s</td><td align="right">8.47 s</td><td align="right">1.46 s</td><td align="right">4.82 s</td></tr></tbody></table>
<h4>⏱️ Find duplicates</h4>
<table><thead><tr><th></th><th>Many small<br><small>read before</small></th><th>Many small<br><small>first read</small></th><th>Few large<br><small>read before</small></th><th>Few large<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>620 ms</b></td><td align="right">🥇 <b>5.62 s</b></td><td align="right">🥇 <b>227 ms</b></td><td align="right">🥇 <b>3.10 s</b></td></tr>
<tr><td>czkawka</td><td align="right">805 ms</td><td align="right">8.60 s</td><td align="right">334 ms</td><td align="right">3.15 s</td></tr>
<tr><td>fclones</td><td align="right">1.29 s</td><td align="right">6.64 s</td><td align="right">298 ms</td><td align="right">6.35 s</td></tr></tbody></table>
<h4>🧠 Most memory at once</h4>
<table><thead><tr><th></th><th>Many folders</th><th>Many files</th></tr></thead><tbody>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right"><b>16 MB</b></td><td align="right"><b>15 MB</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right"><b>26 MB</b></td><td align="right"><b>20 MB</b></td></tr>
<tr><td><b>Diskghost <code>--mft</code></b></td><td align="right"><b>108 MB</b></td><td align="right"><b>109 MB</b></td></tr>
<tr><td>pdu</td><td align="right">🥇 <b>5 MB</b></td><td align="right">🥇 <b>5 MB</b></td></tr>
<tr><td>dua</td><td align="right">18 MB</td><td align="right">14 MB</td></tr>
<tr><td>gdu</td><td align="right">19 MB</td><td align="right">24 MB</td></tr>
<tr><td>dust</td><td align="right">50 MB</td><td align="right">24 MB</td></tr></tbody></table>
<table><thead><tr><th></th><th>Many small<br><small>duplicates</small></th><th>Few large<br><small>duplicates</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right"><b>23 MB</b></td><td align="right">🥇 <b>10 MB</b></td></tr>
<tr><td>fclones</td><td align="right">🥇 <b>19 MB</b></td><td align="right">10 MB</td></tr>
<tr><td>czkawka</td><td align="right">28 MB</td><td align="right">21 MB</td></tr></tbody></table>
<p><sub>AMD EPYC 7763 64-Core Processor, 4 cores, 16 GB, Microsoft Windows Server 2025 Datacenter 10.0.26100.<br>diskghost 0.16.0, dust 1.2.8, dua 3.2.0, gdu 6.0.0, pdu 0.24.1, czkawka 12.0.2, fclones 0.35.0.</sub></p>
</details>
<details>
<summary>🐧 <b>Linux</b> · fastest in 7 of 8</summary>
<h4>⏱️ Scan a folder</h4>
<table><thead><tr><th></th><th>Many folders<br><small>read before</small></th><th>Many folders<br><small>first read</small></th><th>Many files<br><small>read before</small></th><th>Many files<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right">🥇 <b>120 ms</b></td><td align="right">🥇 <b>453 ms</b></td><td align="right">🥇 <b>55 ms</b></td><td align="right">🥇 <b>231 ms</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right"><b>177 ms</b></td><td align="right"><b>496 ms</b></td><td align="right"><b>74 ms</b></td><td align="right">🥇 <b>239 ms</b></td></tr>
<tr><td>pdu</td><td align="right">158 ms</td><td align="right">772 ms</td><td align="right">69 ms</td><td align="right">🥇 <b>241 ms</b></td></tr>
<tr><td>gdu</td><td align="right">143 ms</td><td align="right">595 ms</td><td align="right">81 ms</td><td align="right">252 ms</td></tr>
<tr><td>dust</td><td align="right">206 ms</td><td align="right">805 ms</td><td align="right">88 ms</td><td align="right">271 ms</td></tr>
<tr><td>dua</td><td align="right">273 ms</td><td align="right">811 ms</td><td align="right">137 ms</td><td align="right">288 ms</td></tr></tbody></table>
<h4>⏱️ Find duplicates</h4>
<table><thead><tr><th></th><th>Many small<br><small>read before</small></th><th>Many small<br><small>first read</small></th><th>Few large<br><small>read before</small></th><th>Few large<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>181 ms</b></td><td align="right">🥇 <b>1.04 s</b></td><td align="right">🥇 <b>120 ms</b></td><td align="right"><b>3.25 s</b></td></tr>
<tr><td>fclones</td><td align="right">248 ms</td><td align="right">1.53 s</td><td align="right">185 ms</td><td align="right">🥇 <b>3.23 s</b></td></tr>
<tr><td>czkawka</td><td align="right">207 ms</td><td align="right">1.75 s</td><td align="right">242 ms</td><td align="right">3.29 s</td></tr></tbody></table>
<h4>🧠 Most memory at once</h4>
<table><thead><tr><th></th><th>Many folders</th><th>Many files</th></tr></thead><tbody>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right"><b>5 MB</b></td><td align="right"><b>8 MB</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right"><b>47 MB</b></td><td align="right"><b>15 MB</b></td></tr>
<tr><td>dua</td><td align="right">🥇 <b>4 MB</b></td><td align="right">4 MB</td></tr>
<tr><td>pdu</td><td align="right">4 MB</td><td align="right">🥇 <b>4 MB</b></td></tr>
<tr><td>gdu</td><td align="right">21 MB</td><td align="right">20 MB</td></tr>
<tr><td>dust</td><td align="right">54 MB</td><td align="right">24 MB</td></tr></tbody></table>
<table><thead><tr><th></th><th>Many small<br><small>duplicates</small></th><th>Few large<br><small>duplicates</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right"><b>19 MB</b></td><td align="right">🥇 <b>6 MB</b></td></tr>
<tr><td>fclones</td><td align="right">🥇 <b>15 MB</b></td><td align="right">7 MB</td></tr>
<tr><td>czkawka</td><td align="right">21 MB</td><td align="right">18 MB</td></tr></tbody></table>
<p><sub>AMD EPYC 9V74 80-Core Processor, 4 cores, 16 GB, Ubuntu 26.04.1 LTS, Linux 7.0.0-1024-azure.<br>diskghost 0.16.0, dust 1.2.8, dua 3.2.0, gdu 6.0.0, pdu 0.24.1, czkawka 12.0.2, fclones 0.35.0.</sub></p>
</details>
<details>
<summary>🍎 <b>macOS</b> · fastest in 7 of 8</summary>
<h4>⏱️ Scan a folder</h4>
<table><thead><tr><th></th><th>Many folders<br><small>read before</small></th><th>Many folders<br><small>first read</small></th><th>Many files<br><small>read before</small></th><th>Many files<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right">🥇 <b>342 ms</b></td><td align="right"><b>420 ms</b></td><td align="right">🥇 <b>49 ms</b></td><td align="right">🥇 <b>50 ms</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>333 ms</b></td><td align="right"><b>337 ms</b></td><td align="right"><b>59 ms</b></td><td align="right"><b>63 ms</b></td></tr>
<tr><td>dua</td><td align="right">🥇 <b>327 ms</b></td><td align="right">🥇 <b>283 ms</b></td><td align="right">53 ms</td><td align="right">58 ms</td></tr>
<tr><td>gdu</td><td align="right">433 ms</td><td align="right">463 ms</td><td align="right">72 ms</td><td align="right">77 ms</td></tr>
<tr><td>dust</td><td align="right">730 ms</td><td align="right">806 ms</td><td align="right">95 ms</td><td align="right">99 ms</td></tr>
<tr><td>pdu</td><td align="right">1.25 s</td><td align="right">1.49 s</td><td align="right">366 ms</td><td align="right">482 ms</td></tr></tbody></table>
<h4>⏱️ Find duplicates</h4>
<table><thead><tr><th></th><th>Many small<br><small>read before</small></th><th>Many small<br><small>first read</small></th><th>Few large<br><small>read before</small></th><th>Few large<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>358 ms</b></td><td align="right">🥇 <b>1.11 s</b></td><td align="right">🥇 <b>380 ms</b></td><td align="right">🥇 <b>823 ms</b></td></tr>
<tr><td>czkawka</td><td align="right">605 ms</td><td align="right">1.72 s</td><td align="right">1.07 s</td><td align="right">1.58 s</td></tr></tbody></table>
<p><sub>fclones has no download for macOS.</sub></p>
<h4>🧠 Most memory at once</h4>
<table><thead><tr><th></th><th>Many folders</th><th>Many files</th></tr></thead><tbody>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right"><b>8 MB</b></td><td align="right"><b>10 MB</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right"><b>18 MB</b></td><td align="right"><b>19 MB</b></td></tr>
<tr><td>pdu</td><td align="right">🥇 <b>6 MB</b></td><td align="right">🥇 <b>6 MB</b></td></tr>
<tr><td>dua</td><td align="right">9 MB</td><td align="right">9 MB</td></tr>
<tr><td>gdu</td><td align="right">23 MB</td><td align="right">25 MB</td></tr>
<tr><td>dust</td><td align="right">61 MB</td><td align="right">28 MB</td></tr></tbody></table>
<table><thead><tr><th></th><th>Many small<br><small>duplicates</small></th><th>Few large<br><small>duplicates</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>27 MB</b></td><td align="right">🥇 <b>9 MB</b></td></tr>
<tr><td>czkawka</td><td align="right">28 MB</td><td align="right">17 MB</td></tr></tbody></table>
<p><sub>Apple M1 (Virtual), 3 cores, 7 GB, macOS 26.7.3.<br>diskghost 0.16.0, dust 1.2.8, dua 3.2.0, gdu 6.0.0, pdu 0.24.1, czkawka 12.0.2.</sub></p>
</details>
<p><sub>🥇 is the best, and whoever is within its spread. <i>First read</i>: the folder comes from the drive. <i>Read before</i>: the system still has it in memory. <code>--mft</code> needs administrator rights.</sub></p>
<p><a href="https://github.com/kingchenc/diskghost/tree/benchmark">All results, charts and older runs →</a></p>
<!-- benchmark: end -->
