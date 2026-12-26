<!-- benchmark: made by bench/readme.py of the branch benchmark -->
## 🏁 How fast is it?

<p>Measured on GitHub's machines beside dua, gdu, pdu, dust, czkawka and fclones, all on the same folders.</p>
<table>
<thead><tr><th></th><th>Fastest</th><th>Biggest lead</th></tr></thead>
<tbody>
<tr><td>🪟 <b>Windows</b></td><td><b>3 of 8</b></td><td><b>10.1×</b> as fast as the next: many folders, first read</td></tr>
<tr><td>🐧 <b>Linux</b></td><td><b>8 of 8</b></td><td><b>1.5×</b> as fast as the next: large duplicates, read before</td></tr>
<tr><td>🍎 <b>macOS</b></td><td><b>4 of 8</b></td><td><b>2.3×</b> as fast as the next: large duplicates, read before</td></tr>
</tbody>
</table>
<details open>
<summary>🪟 <b>Windows</b> · fastest in 3 of 8</summary>
<h4>⏱️ Scan a folder</h4>
<table><thead><tr><th></th><th>Many folders<br><small>read before</small></th><th>Many folders<br><small>first read</small></th><th>Many files<br><small>read before</small></th><th>Many files<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>281 ms</b></td><td align="right"><b>3.95 s</b></td><td align="right"><b>51 ms</b></td><td align="right"><b>123 ms</b></td></tr>
<tr><td><b>Diskghost <code>--mft</code></b></td><td align="right"><b>493 ms</b></td><td align="right">🥇 <b>394 ms</b></td><td align="right"><b>452 ms</b></td><td align="right"><b>359 ms</b></td></tr>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right"><b>1.63 s</b></td><td align="right"><b>7.88 s</b></td><td align="right"><b>1.02 s</b></td><td align="right"><b>3.51 s</b></td></tr>
<tr><td>dua</td><td align="right">377 ms</td><td align="right">3.99 s</td><td align="right">🥇 <b>42 ms</b></td><td align="right">🥇 <b>112 ms</b></td></tr>
<tr><td>gdu</td><td align="right">487 ms</td><td align="right">4.26 s</td><td align="right">94 ms</td><td align="right">157 ms</td></tr>
<tr><td>pdu</td><td align="right">2.16 s</td><td align="right">8.10 s</td><td align="right">1.29 s</td><td align="right">4.05 s</td></tr>
<tr><td>dust</td><td align="right">2.35 s</td><td align="right">8.32 s</td><td align="right">1.38 s</td><td align="right">4.12 s</td></tr></tbody></table>
<h4>⏱️ Find duplicates</h4>
<table><thead><tr><th></th><th>Many small<br><small>read before</small></th><th>Many small<br><small>first read</small></th><th>Few large<br><small>read before</small></th><th>Few large<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right"><b>963 ms</b></td><td align="right"><b>9.03 s</b></td><td align="right"><b>434 ms</b></td><td align="right">🥇 <b>3.10 s</b></td></tr>
<tr><td>czkawka</td><td align="right">🥇 <b>812 ms</b></td><td align="right">7.62 s</td><td align="right">332 ms</td><td align="right">3.13 s</td></tr>
<tr><td>fclones</td><td align="right">1.27 s</td><td align="right">🥇 <b>6.32 s</b></td><td align="right">🥇 <b>297 ms</b></td><td align="right">5.54 s</td></tr></tbody></table>
<h4>🧠 Most memory at once</h4>
<table><thead><tr><th></th><th>Many folders</th><th>Many files</th></tr></thead><tbody>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right"><b>16 MB</b></td><td align="right"><b>15 MB</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right"><b>26 MB</b></td><td align="right"><b>21 MB</b></td></tr>
<tr><td><b>Diskghost <code>--mft</code></b></td><td align="right"><b>104 MB</b></td><td align="right"><b>105 MB</b></td></tr>
<tr><td>pdu</td><td align="right">🥇 <b>5 MB</b></td><td align="right">🥇 <b>5 MB</b></td></tr>
<tr><td>dua</td><td align="right">18 MB</td><td align="right">14 MB</td></tr>
<tr><td>gdu</td><td align="right">19 MB</td><td align="right">24 MB</td></tr>
<tr><td>dust</td><td align="right">51 MB</td><td align="right">24 MB</td></tr></tbody></table>
<table><thead><tr><th></th><th>Many small<br><small>duplicates</small></th><th>Few large<br><small>duplicates</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right"><b>25 MB</b></td><td align="right"><b>141 MB</b></td></tr>
<tr><td>fclones</td><td align="right">🥇 <b>19 MB</b></td><td align="right">🥇 <b>11 MB</b></td></tr>
<tr><td>czkawka</td><td align="right">27 MB</td><td align="right">21 MB</td></tr></tbody></table>
<p><sub>AMD EPYC 7763 64-Core Processor, 4 cores, 16 GB, Microsoft Windows Server 2025 Datacenter 10.0.26100.<br>diskghost 0.15.0, dust 1.2.8, dua 3.2.0, gdu 6.0.0, pdu 0.24.1, czkawka 12.0.2, fclones 0.35.0.</sub></p>
</details>
<details>
<summary>🐧 <b>Linux</b> · fastest in 8 of 8</summary>
<h4>⏱️ Scan a folder</h4>
<table><thead><tr><th></th><th>Many folders<br><small>read before</small></th><th>Many folders<br><small>first read</small></th><th>Many files<br><small>read before</small></th><th>Many files<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right">🥇 <b>98 ms</b></td><td align="right">🥇 <b>398 ms</b></td><td align="right">🥇 <b>44 ms</b></td><td align="right">🥇 <b>184 ms</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right"><b>126 ms</b></td><td align="right">🥇 <b>403 ms</b></td><td align="right"><b>56 ms</b></td><td align="right"><b>190 ms</b></td></tr>
<tr><td>gdu</td><td align="right">113 ms</td><td align="right">422 ms</td><td align="right">60 ms</td><td align="right">212 ms</td></tr>
<tr><td>pdu</td><td align="right">133 ms</td><td align="right">626 ms</td><td align="right">56 ms</td><td align="right">211 ms</td></tr>
<tr><td>dust</td><td align="right">164 ms</td><td align="right">657 ms</td><td align="right">68 ms</td><td align="right">225 ms</td></tr>
<tr><td>dua</td><td align="right">192 ms</td><td align="right">642 ms</td><td align="right">95 ms</td><td align="right">230 ms</td></tr></tbody></table>
<h4>⏱️ Find duplicates</h4>
<table><thead><tr><th></th><th>Many small<br><small>read before</small></th><th>Many small<br><small>first read</small></th><th>Few large<br><small>read before</small></th><th>Few large<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>154 ms</b></td><td align="right">🥇 <b>1.51 s</b></td><td align="right">🥇 <b>70 ms</b></td><td align="right">🥇 <b>3.24 s</b></td></tr>
<tr><td>fclones</td><td align="right">184 ms</td><td align="right">1.56 s</td><td align="right">102 ms</td><td align="right">🥇 <b>3.23 s</b></td></tr>
<tr><td>czkawka</td><td align="right">160 ms</td><td align="right">1.73 s</td><td align="right">179 ms</td><td align="right">3.29 s</td></tr></tbody></table>
<h4>🧠 Most memory at once</h4>
<table><thead><tr><th></th><th>Many folders</th><th>Many files</th></tr></thead><tbody>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right"><b>4 MB</b></td><td align="right"><b>8 MB</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right"><b>37 MB</b></td><td align="right"><b>14 MB</b></td></tr>
<tr><td>dua</td><td align="right">🥇 <b>4 MB</b></td><td align="right">4 MB</td></tr>
<tr><td>pdu</td><td align="right">4 MB</td><td align="right">🥇 <b>4 MB</b></td></tr>
<tr><td>gdu</td><td align="right">21 MB</td><td align="right">21 MB</td></tr>
<tr><td>dust</td><td align="right">54 MB</td><td align="right">25 MB</td></tr></tbody></table>
<table><thead><tr><th></th><th>Many small<br><small>duplicates</small></th><th>Few large<br><small>duplicates</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right"><b>27 MB</b></td><td align="right"><b>153 MB</b></td></tr>
<tr><td>fclones</td><td align="right">🥇 <b>15 MB</b></td><td align="right">🥇 <b>7 MB</b></td></tr>
<tr><td>czkawka</td><td align="right">21 MB</td><td align="right">18 MB</td></tr></tbody></table>
<p><sub>AMD EPYC 9V45 96-Core Processor, 4 cores, 16 GB, Ubuntu 26.04.1 LTS, Linux 7.0.0-1024-azure.<br>diskghost 0.15.0, dust 1.2.8, dua 3.2.0, gdu 6.0.0, pdu 0.24.1, czkawka 12.0.2, fclones 0.35.0.</sub></p>
</details>
<details>
<summary>🍎 <b>macOS</b> · fastest in 4 of 8</summary>
<h4>⏱️ Scan a folder</h4>
<table><thead><tr><th></th><th>Many folders<br><small>read before</small></th><th>Many folders<br><small>first read</small></th><th>Many files<br><small>read before</small></th><th>Many files<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right"><b>842 ms</b></td><td align="right"><b>1.23 s</b></td><td align="right"><b>144 ms</b></td><td align="right"><b>130 ms</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right"><b>687 ms</b></td><td align="right"><b>808 ms</b></td><td align="right"><b>151 ms</b></td><td align="right"><b>210 ms</b></td></tr>
<tr><td>dua</td><td align="right">🥇 <b>450 ms</b></td><td align="right">🥇 <b>535 ms</b></td><td align="right">🥇 <b>82 ms</b></td><td align="right">🥇 <b>111 ms</b></td></tr>
<tr><td>gdu</td><td align="right">688 ms</td><td align="right">669 ms</td><td align="right">107 ms</td><td align="right">202 ms</td></tr>
<tr><td>dust</td><td align="right">1.01 s</td><td align="right">1.32 s</td><td align="right">159 ms</td><td align="right">190 ms</td></tr>
<tr><td>pdu</td><td align="right">1.79 s</td><td align="right">2.18 s</td><td align="right">464 ms</td><td align="right">780 ms</td></tr></tbody></table>
<h4>⏱️ Find duplicates</h4>
<table><thead><tr><th></th><th>Many small<br><small>read before</small></th><th>Many small<br><small>first read</small></th><th>Few large<br><small>read before</small></th><th>Few large<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>706 ms</b></td><td align="right">🥇 <b>2.13 s</b></td><td align="right">🥇 <b>624 ms</b></td><td align="right">🥇 <b>1.27 s</b></td></tr>
<tr><td>czkawka</td><td align="right">1.04 s</td><td align="right">2.67 s</td><td align="right">1.47 s</td><td align="right">1.53 s</td></tr></tbody></table>
<p><sub>fclones has no download for macOS.</sub></p>
<h4>🧠 Most memory at once</h4>
<table><thead><tr><th></th><th>Many folders</th><th>Many files</th></tr></thead><tbody>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right"><b>8 MB</b></td><td align="right"><b>10 MB</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right"><b>22 MB</b></td><td align="right"><b>17 MB</b></td></tr>
<tr><td>pdu</td><td align="right">🥇 <b>6 MB</b></td><td align="right">🥇 <b>6 MB</b></td></tr>
<tr><td>dua</td><td align="right">9 MB</td><td align="right">9 MB</td></tr>
<tr><td>gdu</td><td align="right">24 MB</td><td align="right">25 MB</td></tr>
<tr><td>dust</td><td align="right">61 MB</td><td align="right">28 MB</td></tr></tbody></table>
<table><thead><tr><th></th><th>Many small<br><small>duplicates</small></th><th>Few large<br><small>duplicates</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right"><b>33 MB</b></td><td align="right"><b>128 MB</b></td></tr>
<tr><td>czkawka</td><td align="right">🥇 <b>28 MB</b></td><td align="right">🥇 <b>17 MB</b></td></tr></tbody></table>
<p><sub>Apple M1 (Virtual), 3 cores, 7 GB, macOS 26.7.3.<br>diskghost 0.15.0, dust 1.2.8, dua 3.2.0, gdu 6.0.0, pdu 0.24.1, czkawka 12.0.2.</sub></p>
</details>
<p><sub>🥇 is the best, and whoever is within its spread. <i>First read</i>: the folder comes from the drive. <i>Read before</i>: the system still has it in memory. <code>--mft</code> needs administrator rights.</sub></p>
<p><a href="https://github.com/kingchenc/diskghost/tree/benchmark">All results, charts and older runs →</a></p>
<!-- benchmark: end -->
