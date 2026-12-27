<!-- benchmark: made by bench/readme.py of the branch benchmark -->
## 🏁 How fast is it?

<p>Measured on GitHub's machines beside dua, gdu, pdu, dust, czkawka and fclones, all on the same folders.</p>
<table>
<thead><tr><th></th><th>Fastest</th><th>Biggest lead</th></tr></thead>
<tbody>
<tr><td>🪟 <b>Windows</b></td><td><b>6 of 8</b></td><td><b>3.5×</b> as fast as the next: many folders, first read</td></tr>
<tr><td>🐧 <b>Linux</b></td><td><b>8 of 8</b></td><td><b>1.5×</b> as fast as the next: large duplicates, read before</td></tr>
<tr><td>🍎 <b>macOS</b></td><td><b>7 of 8</b></td><td><b>2.2×</b> as fast as the next: large duplicates, read before</td></tr>
</tbody>
</table>
<details open>
<summary>🪟 <b>Windows</b> · fastest in 6 of 8</summary>
<h4>⏱️ Scan a folder</h4>
<table><thead><tr><th></th><th>Many folders<br><small>read before</small></th><th>Many folders<br><small>first read</small></th><th>Many files<br><small>read before</small></th><th>Many files<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>140&nbsp;ms</b></td><td align="right"><b>1.77&nbsp;s</b></td><td align="right"><b>33&nbsp;ms</b></td><td align="right">🥇 <b>56&nbsp;ms</b></td></tr>
<tr><td><b>Diskghost <code>--mft</code></b></td><td align="right"><b>581&nbsp;ms</b></td><td align="right">🥇 <b>517&nbsp;ms</b></td><td align="right"><b>520&nbsp;ms</b></td><td align="right"><b>471&nbsp;ms</b></td></tr>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right"><b>715&nbsp;ms</b></td><td align="right"><b>3.42&nbsp;s</b></td><td align="right"><b>486&nbsp;ms</b></td><td align="right"><b>1.59&nbsp;s</b></td></tr>
<tr><td>dua</td><td align="right">170&nbsp;ms</td><td align="right">1.79&nbsp;s</td><td align="right">🥇 <b>31&nbsp;ms</b></td><td align="right">57&nbsp;ms</td></tr>
<tr><td>gdu</td><td align="right">214&nbsp;ms</td><td align="right">1.89&nbsp;s</td><td align="right">58&nbsp;ms</td><td align="right">83&nbsp;ms</td></tr>
<tr><td>pdu</td><td align="right">854&nbsp;ms</td><td align="right">3.50&nbsp;s</td><td align="right">534&nbsp;ms</td><td align="right">1.90&nbsp;s</td></tr>
<tr><td>dust</td><td align="right">968&nbsp;ms</td><td align="right">3.71&nbsp;s</td><td align="right">604&nbsp;ms</td><td align="right">1.99&nbsp;s</td></tr></tbody></table>
<h4>⏱️ Find duplicates</h4>
<table><thead><tr><th></th><th>Many small<br><small>read before</small></th><th>Many small<br><small>first read</small></th><th>Few large<br><small>read before</small></th><th>Few large<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>297&nbsp;ms</b></td><td align="right">🥇 <b>2.30&nbsp;s</b></td><td align="right"><b>107&nbsp;ms</b></td><td align="right">🥇 <b>2.39&nbsp;s</b></td></tr>
<tr><td>fclones</td><td align="right">525&nbsp;ms</td><td align="right">2.72&nbsp;s</td><td align="right">🥇 <b>98&nbsp;ms</b></td><td align="right">2.49&nbsp;s</td></tr>
<tr><td>czkawka</td><td align="right">440&nbsp;ms</td><td align="right">3.78&nbsp;s</td><td align="right">200&nbsp;ms</td><td align="right">2.47&nbsp;s</td></tr></tbody></table>
<h4>🧠 Most memory at once</h4>
<table><thead><tr><th></th><th>Many folders</th><th>Many files</th></tr></thead><tbody>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right"><b>18&nbsp;MB</b></td><td align="right"><b>16&nbsp;MB</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right"><b>26&nbsp;MB</b></td><td align="right"><b>18&nbsp;MB</b></td></tr>
<tr><td><b>Diskghost <code>--mft</code></b></td><td align="right"><b>107&nbsp;MB</b></td><td align="right"><b>107&nbsp;MB</b></td></tr>
<tr><td>pdu</td><td align="right">🥇 <b>5&nbsp;MB</b></td><td align="right">🥇 <b>5&nbsp;MB</b></td></tr>
<tr><td>dua</td><td align="right">18&nbsp;MB</td><td align="right">14&nbsp;MB</td></tr>
<tr><td>gdu</td><td align="right">20&nbsp;MB</td><td align="right">24&nbsp;MB</td></tr>
<tr><td>dust</td><td align="right">51&nbsp;MB</td><td align="right">25&nbsp;MB</td></tr></tbody></table>
<table><thead><tr><th></th><th>Many small<br><small>duplicates</small></th><th>Few large<br><small>duplicates</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right"><b>23&nbsp;MB</b></td><td align="right">🥇 <b>10&nbsp;MB</b></td></tr>
<tr><td>fclones</td><td align="right">🥇 <b>19&nbsp;MB</b></td><td align="right">11&nbsp;MB</td></tr>
<tr><td>czkawka</td><td align="right">27&nbsp;MB</td><td align="right">21&nbsp;MB</td></tr></tbody></table>
<p><sub>AMD EPYC 9V45 96-Core Processor, 4 cores, 16 GB, Microsoft Windows Server 2025 Datacenter 10.0.26100.<br>diskghost 0.17.0, dust 1.2.8, dua 3.2.0, gdu 6.0.0, pdu 0.24.1, czkawka 12.0.2, fclones 0.35.0.</sub></p>
</details>
<details>
<summary>🐧 <b>Linux</b> · fastest in 8 of 8</summary>
<h4>⏱️ Scan a folder</h4>
<table><thead><tr><th></th><th>Many folders<br><small>read before</small></th><th>Many folders<br><small>first read</small></th><th>Many files<br><small>read before</small></th><th>Many files<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right">🥇 <b>115&nbsp;ms</b></td><td align="right">🥇 <b>416&nbsp;ms</b></td><td align="right">🥇 <b>52&nbsp;ms</b></td><td align="right">🥇 <b>204&nbsp;ms</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right"><b>161&nbsp;ms</b></td><td align="right"><b>436&nbsp;ms</b></td><td align="right"><b>69&nbsp;ms</b></td><td align="right"><b>217&nbsp;ms</b></td></tr>
<tr><td>gdu</td><td align="right">136&nbsp;ms</td><td align="right">531&nbsp;ms</td><td align="right">76&nbsp;ms</td><td align="right">226&nbsp;ms</td></tr>
<tr><td>pdu</td><td align="right">154&nbsp;ms</td><td align="right">672&nbsp;ms</td><td align="right">66&nbsp;ms</td><td align="right">227&nbsp;ms</td></tr>
<tr><td>dust</td><td align="right">195&nbsp;ms</td><td align="right">732&nbsp;ms</td><td align="right">83&nbsp;ms</td><td align="right">247&nbsp;ms</td></tr>
<tr><td>dua</td><td align="right">267&nbsp;ms</td><td align="right">719&nbsp;ms</td><td align="right">136&nbsp;ms</td><td align="right">259&nbsp;ms</td></tr></tbody></table>
<h4>⏱️ Find duplicates</h4>
<table><thead><tr><th></th><th>Many small<br><small>read before</small></th><th>Many small<br><small>first read</small></th><th>Few large<br><small>read before</small></th><th>Few large<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>164&nbsp;ms</b></td><td align="right">🥇 <b>1.04&nbsp;s</b></td><td align="right">🥇 <b>118&nbsp;ms</b></td><td align="right">🥇 <b>3.25&nbsp;s</b></td></tr>
<tr><td>fclones</td><td align="right">235&nbsp;ms</td><td align="right">1.49&nbsp;s</td><td align="right">180&nbsp;ms</td><td align="right">🥇 <b>3.24&nbsp;s</b></td></tr>
<tr><td>czkawka</td><td align="right">184&nbsp;ms</td><td align="right">1.74&nbsp;s</td><td align="right">241&nbsp;ms</td><td align="right">3.28&nbsp;s</td></tr></tbody></table>
<h4>🧠 Most memory at once</h4>
<table><thead><tr><th></th><th>Many folders</th><th>Many files</th></tr></thead><tbody>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right"><b>5&nbsp;MB</b></td><td align="right"><b>8&nbsp;MB</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right"><b>44&nbsp;MB</b></td><td align="right"><b>16&nbsp;MB</b></td></tr>
<tr><td>pdu</td><td align="right">🥇 <b>4&nbsp;MB</b></td><td align="right">🥇 <b>4&nbsp;MB</b></td></tr>
<tr><td>dua</td><td align="right">🥇 <b>4&nbsp;MB</b></td><td align="right">4&nbsp;MB</td></tr>
<tr><td>gdu</td><td align="right">21&nbsp;MB</td><td align="right">21&nbsp;MB</td></tr>
<tr><td>dust</td><td align="right">54&nbsp;MB</td><td align="right">24&nbsp;MB</td></tr></tbody></table>
<table><thead><tr><th></th><th>Many small<br><small>duplicates</small></th><th>Few large<br><small>duplicates</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right"><b>19&nbsp;MB</b></td><td align="right">🥇 <b>6&nbsp;MB</b></td></tr>
<tr><td>fclones</td><td align="right">🥇 <b>15&nbsp;MB</b></td><td align="right">7&nbsp;MB</td></tr>
<tr><td>czkawka</td><td align="right">21&nbsp;MB</td><td align="right">18&nbsp;MB</td></tr></tbody></table>
<p><sub>AMD EPYC 9V74 80-Core Processor, 4 cores, 16 GB, Ubuntu 26.04.1 LTS, Linux 7.0.0-1024-azure.<br>diskghost 0.17.0, dust 1.2.8, dua 3.2.0, gdu 6.0.0, pdu 0.24.1, czkawka 12.0.2, fclones 0.35.0.</sub></p>
</details>
<details>
<summary>🍎 <b>macOS</b> · fastest in 7 of 8</summary>
<h4>⏱️ Scan a folder</h4>
<table><thead><tr><th></th><th>Many folders<br><small>read before</small></th><th>Many folders<br><small>first read</small></th><th>Many files<br><small>read before</small></th><th>Many files<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right"><b>536&nbsp;ms</b></td><td align="right"><b>656&nbsp;ms</b></td><td align="right">🥇 <b>112&nbsp;ms</b></td><td align="right">🥇 <b>116&nbsp;ms</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>461&nbsp;ms</b></td><td align="right"><b>749&nbsp;ms</b></td><td align="right"><b>134&nbsp;ms</b></td><td align="right">🥇 <b>116&nbsp;ms</b></td></tr>
<tr><td>dua</td><td align="right">🥇 <b>459&nbsp;ms</b></td><td align="right">🥇 <b>513&nbsp;ms</b></td><td align="right">🥇 <b>110&nbsp;ms</b></td><td align="right">132&nbsp;ms</td></tr>
<tr><td>gdu</td><td align="right">691&nbsp;ms</td><td align="right">721&nbsp;ms</td><td align="right">136&nbsp;ms</td><td align="right">155&nbsp;ms</td></tr>
<tr><td>dust</td><td align="right">1.10&nbsp;s</td><td align="right">2.22&nbsp;s</td><td align="right">220&nbsp;ms</td><td align="right">165&nbsp;ms</td></tr>
<tr><td>pdu</td><td align="right">1.96&nbsp;s</td><td align="right">2.34&nbsp;s</td><td align="right">509&nbsp;ms</td><td align="right">1.16&nbsp;s</td></tr></tbody></table>
<h4>⏱️ Find duplicates</h4>
<table><thead><tr><th></th><th>Many small<br><small>read before</small></th><th>Many small<br><small>first read</small></th><th>Few large<br><small>read before</small></th><th>Few large<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>652&nbsp;ms</b></td><td align="right">🥇 <b>3.13&nbsp;s</b></td><td align="right">🥇 <b>729&nbsp;ms</b></td><td align="right">🥇 <b>1.23&nbsp;s</b></td></tr>
<tr><td>czkawka</td><td align="right">1.10&nbsp;s</td><td align="right">3.71&nbsp;s</td><td align="right">1.61&nbsp;s</td><td align="right">2.12&nbsp;s</td></tr></tbody></table>
<p><sub>fclones has no download for macOS.</sub></p>
<h4>🧠 Most memory at once</h4>
<table><thead><tr><th></th><th>Many folders</th><th>Many files</th></tr></thead><tbody>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right"><b>8&nbsp;MB</b></td><td align="right"><b>10&nbsp;MB</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right"><b>18&nbsp;MB</b></td><td align="right"><b>18&nbsp;MB</b></td></tr>
<tr><td>pdu</td><td align="right">🥇 <b>6&nbsp;MB</b></td><td align="right">🥇 <b>6&nbsp;MB</b></td></tr>
<tr><td>dua</td><td align="right">9&nbsp;MB</td><td align="right">9&nbsp;MB</td></tr>
<tr><td>gdu</td><td align="right">23&nbsp;MB</td><td align="right">25&nbsp;MB</td></tr>
<tr><td>dust</td><td align="right">61&nbsp;MB</td><td align="right">28&nbsp;MB</td></tr></tbody></table>
<table><thead><tr><th></th><th>Many small<br><small>duplicates</small></th><th>Few large<br><small>duplicates</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>26&nbsp;MB</b></td><td align="right">🥇 <b>9&nbsp;MB</b></td></tr>
<tr><td>czkawka</td><td align="right">28&nbsp;MB</td><td align="right">17&nbsp;MB</td></tr></tbody></table>
<p><sub>Apple M1 (Virtual), 3 cores, 7 GB, macOS 26.7.3.<br>diskghost 0.17.0, dust 1.2.8, dua 3.2.0, gdu 6.0.0, pdu 0.24.1, czkawka 12.0.2.</sub></p>
</details>
<p><sub>🥇 is the best, and whoever is within its spread. <i>First read</i>: the folder comes from the drive. <i>Read before</i>: the system still has it in memory. <code>--mft</code> needs administrator rights.</sub></p>
<p><a href="https://github.com/kingchenc/diskghost/tree/benchmark">All results, charts and older runs →</a></p>
<!-- benchmark: end -->
