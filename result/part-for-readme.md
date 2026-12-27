<!-- benchmark: made by bench/readme.py of the branch benchmark -->
## 🏁 How fast is it?

<p>Measured on GitHub's machines beside dua, gdu, pdu, dust, czkawka and fclones, all on the same folders.</p>
<table>
<thead><tr><th></th><th>Fastest</th><th>Biggest lead</th></tr></thead>
<tbody>
<tr><td>🪟 <b>Windows</b></td><td><b>5 of 8</b></td><td><b>3.7×</b> as fast as the next: many folders, first read</td></tr>
<tr><td>🐧 <b>Linux</b></td><td><b>8 of 8</b></td><td><b>1.8×</b> as fast as the next: large duplicates, read before</td></tr>
<tr><td>🍎 <b>macOS</b></td><td><b>6 of 8</b></td><td><b>3.0×</b> as fast as the next: large duplicates, read before</td></tr>
</tbody>
</table>
<details open>
<summary>🪟 <b>Windows</b> · fastest in 5 of 8</summary>
<h4>⏱️ Scan a folder</h4>
<table><thead><tr><th></th><th>Many folders<br><small>read before</small></th><th>Many folders<br><small>first read</small></th><th>Many files<br><small>read before</small></th><th>Many files<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>148&nbsp;ms</b></td><td align="right"><b>1.97&nbsp;s</b></td><td align="right"><b>32&nbsp;ms</b></td><td align="right"><b>63&nbsp;ms</b></td></tr>
<tr><td><b>Diskghost <code>--mft</code></b></td><td align="right"><b>596&nbsp;ms</b></td><td align="right">🥇 <b>522&nbsp;ms</b></td><td align="right"><b>535&nbsp;ms</b></td><td align="right"><b>477&nbsp;ms</b></td></tr>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right"><b>748&nbsp;ms</b></td><td align="right"><b>3.77&nbsp;s</b></td><td align="right"><b>455&nbsp;ms</b></td><td align="right"><b>1.69&nbsp;s</b></td></tr>
<tr><td>dua</td><td align="right">170&nbsp;ms</td><td align="right">1.94&nbsp;s</td><td align="right">🥇 <b>28&nbsp;ms</b></td><td align="right">🥇 <b>60&nbsp;ms</b></td></tr>
<tr><td>gdu</td><td align="right">215&nbsp;ms</td><td align="right">2.01&nbsp;s</td><td align="right">54&nbsp;ms</td><td align="right">83&nbsp;ms</td></tr>
<tr><td>pdu</td><td align="right">882&nbsp;ms</td><td align="right">3.78&nbsp;s</td><td align="right">491&nbsp;ms</td><td align="right">2.06&nbsp;s</td></tr>
<tr><td>dust</td><td align="right">982&nbsp;ms</td><td align="right">3.83&nbsp;s</td><td align="right">537&nbsp;ms</td><td align="right">2.12&nbsp;s</td></tr></tbody></table>
<h4>⏱️ Find duplicates</h4>
<table><thead><tr><th></th><th>Many small<br><small>read before</small></th><th>Many small<br><small>first read</small></th><th>Few large<br><small>read before</small></th><th>Few large<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>258&nbsp;ms</b></td><td align="right">🥇 <b>2.68&nbsp;s</b></td><td align="right"><b>104&nbsp;ms</b></td><td align="right">🥇 <b>2.44&nbsp;s</b></td></tr>
<tr><td>fclones</td><td align="right">414&nbsp;ms</td><td align="right">2.94&nbsp;s</td><td align="right">🥇 <b>92&nbsp;ms</b></td><td align="right">2.58&nbsp;s</td></tr>
<tr><td>czkawka</td><td align="right">385&nbsp;ms</td><td align="right">4.19&nbsp;s</td><td align="right">197&nbsp;ms</td><td align="right">2.51&nbsp;s</td></tr></tbody></table>
<h4>🧠 Most memory at once</h4>
<table><thead><tr><th></th><th>Many folders</th><th>Many files</th></tr></thead><tbody>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right"><b>18&nbsp;MB</b></td><td align="right"><b>16&nbsp;MB</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right"><b>26&nbsp;MB</b></td><td align="right"><b>20&nbsp;MB</b></td></tr>
<tr><td><b>Diskghost <code>--mft</code></b></td><td align="right"><b>107&nbsp;MB</b></td><td align="right"><b>107&nbsp;MB</b></td></tr>
<tr><td>pdu</td><td align="right">🥇 <b>5&nbsp;MB</b></td><td align="right">🥇 <b>5&nbsp;MB</b></td></tr>
<tr><td>dua</td><td align="right">18&nbsp;MB</td><td align="right">14&nbsp;MB</td></tr>
<tr><td>gdu</td><td align="right">19&nbsp;MB</td><td align="right">24&nbsp;MB</td></tr>
<tr><td>dust</td><td align="right">50&nbsp;MB</td><td align="right">24&nbsp;MB</td></tr></tbody></table>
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
<tr><td><b>Diskghost <code>du</code></b></td><td align="right">🥇 <b>108&nbsp;ms</b></td><td align="right">🥇 <b>396&nbsp;ms</b></td><td align="right">🥇 <b>50&nbsp;ms</b></td><td align="right">🥇 <b>202&nbsp;ms</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right"><b>161&nbsp;ms</b></td><td align="right">🥇 <b>407&nbsp;ms</b></td><td align="right"><b>65&nbsp;ms</b></td><td align="right"><b>212&nbsp;ms</b></td></tr>
<tr><td>pdu</td><td align="right">148&nbsp;ms</td><td align="right">672&nbsp;ms</td><td align="right">64&nbsp;ms</td><td align="right">228&nbsp;ms</td></tr>
<tr><td>gdu</td><td align="right">126&nbsp;ms</td><td align="right">472&nbsp;ms</td><td align="right">71&nbsp;ms</td><td align="right">233&nbsp;ms</td></tr>
<tr><td>dust</td><td align="right">185&nbsp;ms</td><td align="right">712&nbsp;ms</td><td align="right">79&nbsp;ms</td><td align="right">245&nbsp;ms</td></tr>
<tr><td>dua</td><td align="right">215&nbsp;ms</td><td align="right">686&nbsp;ms</td><td align="right">106&nbsp;ms</td><td align="right">249&nbsp;ms</td></tr></tbody></table>
<h4>⏱️ Find duplicates</h4>
<table><thead><tr><th></th><th>Many small<br><small>read before</small></th><th>Many small<br><small>first read</small></th><th>Few large<br><small>read before</small></th><th>Few large<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>153&nbsp;ms</b></td><td align="right">🥇 <b>1.03&nbsp;s</b></td><td align="right">🥇 <b>66&nbsp;ms</b></td><td align="right">🥇 <b>3.24&nbsp;s</b></td></tr>
<tr><td>fclones</td><td align="right">212&nbsp;ms</td><td align="right">1.57&nbsp;s</td><td align="right">118&nbsp;ms</td><td align="right">🥇 <b>3.22&nbsp;s</b></td></tr>
<tr><td>czkawka</td><td align="right">186&nbsp;ms</td><td align="right">1.75&nbsp;s</td><td align="right">182&nbsp;ms</td><td align="right">3.27&nbsp;s</td></tr></tbody></table>
<h4>🧠 Most memory at once</h4>
<table><thead><tr><th></th><th>Many folders</th><th>Many files</th></tr></thead><tbody>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right"><b>5&nbsp;MB</b></td><td align="right"><b>8&nbsp;MB</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right"><b>46&nbsp;MB</b></td><td align="right"><b>15&nbsp;MB</b></td></tr>
<tr><td>pdu</td><td align="right">🥇 <b>4&nbsp;MB</b></td><td align="right">🥇 <b>4&nbsp;MB</b></td></tr>
<tr><td>dua</td><td align="right">🥇 <b>4&nbsp;MB</b></td><td align="right">4&nbsp;MB</td></tr>
<tr><td>gdu</td><td align="right">21&nbsp;MB</td><td align="right">21&nbsp;MB</td></tr>
<tr><td>dust</td><td align="right">54&nbsp;MB</td><td align="right">24&nbsp;MB</td></tr></tbody></table>
<table><thead><tr><th></th><th>Many small<br><small>duplicates</small></th><th>Few large<br><small>duplicates</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right"><b>19&nbsp;MB</b></td><td align="right">🥇 <b>6&nbsp;MB</b></td></tr>
<tr><td>fclones</td><td align="right">🥇 <b>15&nbsp;MB</b></td><td align="right">7&nbsp;MB</td></tr>
<tr><td>czkawka</td><td align="right">21&nbsp;MB</td><td align="right">18&nbsp;MB</td></tr></tbody></table>
<p><sub>AMD EPYC 9V45 96-Core Processor, 4 cores, 16 GB, Ubuntu 26.04.1 LTS, Linux 7.0.0-1024-azure.<br>diskghost 0.17.0, dust 1.2.8, dua 3.2.0, gdu 6.0.0, pdu 0.24.1, czkawka 12.0.2, fclones 0.35.0.</sub></p>
</details>
<details>
<summary>🍎 <b>macOS</b> · fastest in 6 of 8</summary>
<h4>⏱️ Scan a folder</h4>
<table><thead><tr><th></th><th>Many folders<br><small>read before</small></th><th>Many folders<br><small>first read</small></th><th>Many files<br><small>read before</small></th><th>Many files<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right"><b>537&nbsp;ms</b></td><td align="right"><b>551&nbsp;ms</b></td><td align="right">🥇 <b>81&nbsp;ms</b></td><td align="right">🥇 <b>98&nbsp;ms</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right"><b>531&nbsp;ms</b></td><td align="right"><b>960&nbsp;ms</b></td><td align="right"><b>100&nbsp;ms</b></td><td align="right"><b>127&nbsp;ms</b></td></tr>
<tr><td>dua</td><td align="right">🥇 <b>492&nbsp;ms</b></td><td align="right">🥇 <b>489&nbsp;ms</b></td><td align="right">86&nbsp;ms</td><td align="right">🥇 <b>95&nbsp;ms</b></td></tr>
<tr><td>gdu</td><td align="right">662&nbsp;ms</td><td align="right">834&nbsp;ms</td><td align="right">111&nbsp;ms</td><td align="right">130&nbsp;ms</td></tr>
<tr><td>dust</td><td align="right">1.09&nbsp;s</td><td align="right">1.55&nbsp;s</td><td align="right">166&nbsp;ms</td><td align="right">155&nbsp;ms</td></tr>
<tr><td>pdu</td><td align="right">2.07&nbsp;s</td><td align="right">2.22&nbsp;s</td><td align="right">468&nbsp;ms</td><td align="right">695&nbsp;ms</td></tr></tbody></table>
<h4>⏱️ Find duplicates</h4>
<table><thead><tr><th></th><th>Many small<br><small>read before</small></th><th>Many small<br><small>first read</small></th><th>Few large<br><small>read before</small></th><th>Few large<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>615&nbsp;ms</b></td><td align="right">🥇 <b>1.60&nbsp;s</b></td><td align="right">🥇 <b>475&nbsp;ms</b></td><td align="right">🥇 <b>671&nbsp;ms</b></td></tr>
<tr><td>czkawka</td><td align="right">1.07&nbsp;s</td><td align="right">2.73&nbsp;s</td><td align="right">1.41&nbsp;s</td><td align="right">1.41&nbsp;s</td></tr></tbody></table>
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
