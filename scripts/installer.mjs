import { createHash } from 'node:crypto';
import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

// WiX v5. One auto-GUID component per installed file keeps upgrades stable.
const [payload, work, version] = process.argv.slice(2);
if (!/^\d+\.\d+\.\d+$/.test(version)) throw new Error('Expected a numeric MSI version');
const escape = value => value.replaceAll('&', '&amp;').replaceAll('"', '&quot;').replaceAll('<', '&lt;');
const id = path => createHash('sha256').update(path).digest('hex').slice(0, 32);
const features = [];
function directory(relative) {
  return readdirSync(join(payload, relative), { withFileTypes: true }).map(entry => {
    const path = join(relative, entry.name);
    const key = id(path);
    const name = escape(entry.name);
    if (entry.isDirectory()) {
      return '<Directory Id="D' + key + '" Name="' + name + '">' + directory(path) + '</Directory>';
    }
    if (!entry.isFile()) throw new Error('Unexpected installer input: ' + path);
    const shortcut = path === 'wispr-broke.exe'
      ? '<Shortcut Id="StartMenu" Directory="ProgramMenuFolder" Name="Wispr Broke" Advertise="yes" Arguments="--settings" WorkingDirectory="INSTALLFOLDER" Icon="AppIcon.ico" />'
      : '';
    features.push('<ComponentRef Id="C' + key + '" />');
    return '<Component Id="C' + key + '" Guid="*"><File Id="F' + key + '" Name="' + name +
      '" Source="' + escape(join(payload, path)) + '" KeyPath="yes">' + shortcut + '</File></Component>';
  }).join('\n');
}
const body = directory('');
const license = readFileSync(join(payload, 'LICENSE'), 'utf8')
  .replace(/[{}\\]/g, '\\$&').replace(/\r?\n/g, '\\par\n');
writeFileSync(join(work, 'license.rtf'), '{\\rtf1\\ansi\\deff0{\\fonttbl{\\f0 Segoe UI;}}\\f0\\fs18 ' + license + '}');
writeFileSync(join(work, 'product.wxs'), `<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs" xmlns:ui="http://wixtoolset.org/schemas/v4/wxs/ui">
  <Package Name="Wispr Broke" Manufacturer="anmxlr" Version="${version}"
           UpgradeCode="83CE7070-B24B-4CAD-B908-09D65722D09F" Scope="perMachine" InstallerVersion="500">
    <MajorUpgrade DowngradeErrorMessage="A newer version of Wispr Broke is already installed." />
    <MediaTemplate EmbedCab="yes" CompressionLevel="high" />
    <Icon Id="AppIcon.ico" SourceFile="${escape(join(payload, 'wispr-broke.ico'))}" />
    <Property Id="ARPPRODUCTICON" Value="AppIcon.ico" />
    <Property Id="ARPURLINFOABOUT" Value="https://anmxlr.dev/wisprbroke" />
    <StandardDirectory Id="ProgramMenuFolder" />
    <StandardDirectory Id="ProgramFiles64Folder">
      <Directory Id="INSTALLFOLDER" Name="Wispr Broke">
        ${body}
      </Directory>
    </StandardDirectory>
    <Feature Id="Product" Title="Wispr Broke" Level="1">${features.join('\n')}</Feature>
    <ui:WixUI Id="WixUI_Minimal" />
    <WixVariable Id="WixUILicenseRtf" Value="${escape(join(work, 'license.rtf'))}" />
  </Package>
</Wix>`);
