Source: "{#SourceDir}\BibleDesk.exe"; DestDir: "{app}"; Flags: ignoreversion; BeforeInstall: CheckTarget('BibleDesk.exe'); AfterInstall: VerifyDesktop
Source: "{#SourceDir}\Apache-2.0.txt"; DestDir: "{app}"; Flags: onlyifdoesntexist
Source: "{#SourceDir}\BSD-2-Clause.txt"; DestDir: "{app}"; Flags: onlyifdoesntexist
Source: "{#SourceDir}\CHANGELOG.md"; DestDir: "{app}"; Flags: onlyifdoesntexist
Source: "{#SourceDir}\ISC.txt"; DestDir: "{app}"; Flags: onlyifdoesntexist
Source: "{#SourceDir}\LICENSE.txt"; DestDir: "{app}"; Flags: onlyifdoesntexist
Source: "{#SourceDir}\LLVM-exception.txt"; DestDir: "{app}"; Flags: onlyifdoesntexist
Source: "{#SourceDir}\MIT.txt"; DestDir: "{app}"; Flags: onlyifdoesntexist
Source: "{#SourceDir}\OFL-1.1.txt"; DestDir: "{app}"; Flags: onlyifdoesntexist
Source: "{#SourceDir}\README.md"; DestDir: "{app}"; Flags: onlyifdoesntexist
Source: "{#SourceDir}\RELEASE-MANIFEST.json"; DestDir: "{app}"; Flags: ignoreversion; BeforeInstall: CheckTarget('RELEASE-MANIFEST.json'); AfterInstall: VerifyPayload
Source: "{#SourceDir}\Rust notices.html"; DestDir: "{app}"; Flags: onlyifdoesntexist
Source: "{#SourceDir}\TEXT-SOURCES.txt"; DestDir: "{app}"; Flags: onlyifdoesntexist
Source: "{#SourceDir}\THIRD-PARTY.txt"; DestDir: "{app}"; Flags: onlyifdoesntexist
Source: "{#SourceDir}\Unicode-3.0.txt"; DestDir: "{app}"; Flags: onlyifdoesntexist
Source: "{#SourceDir}\UNSIGNED-NOTICE.txt"; DestDir: "{app}"; Flags: onlyifdoesntexist
Source: "{#SourceDir}\Apache-2.0.txt"; DestDir: "{app}\notices\1.0.0"; Flags: onlyifdoesntexist; BeforeInstall: CheckExtra('notices\1.0.0\Apache-2.0.txt', '074e6e32c86a4c0ef8b3ed25b721ca23aca83df277cd88106ef7177c354615ff')
Source: "{#SourceDir}\approved-private-us-editions\asv.json"; DestDir: "{app}\approved-private-us-editions"; Flags: onlyifdoesntexist; Tasks: privateeditions; BeforeInstall: CheckExtra('approved-private-us-editions\asv.json', '21c75042fd6822cd3512ce5208652e3e720d10d9aaa67b4218994715b4f1012a')
Source: "{#SourceDir}\approved-private-us-editions\bsb.tsv"; DestDir: "{app}\approved-private-us-editions"; Flags: onlyifdoesntexist; Tasks: privateeditions; BeforeInstall: CheckExtra('approved-private-us-editions\bsb.tsv', '690ee024ca9fa3673f5ffaf87bd961545c9bbc16b5b4ba2fab83d9338c3cf08e')
Source: "{#SourceDir}\approved-private-us-editions\dby.json"; DestDir: "{app}\approved-private-us-editions"; Flags: onlyifdoesntexist; Tasks: privateeditions; BeforeInstall: CheckExtra('approved-private-us-editions\dby.json', '622766bb78001ebf878a63b62a3b98973f4954d5cd6e1de7bc1a0117d17458ca')
Source: "{#SourceDir}\approved-private-us-editions\ylt.json"; DestDir: "{app}\approved-private-us-editions"; Flags: onlyifdoesntexist; Tasks: privateeditions; BeforeInstall: CheckExtra('approved-private-us-editions\ylt.json', '118e88eb10ddfd32c6d6dc1c78f59bfa0793c9caadcb2bd5295b337a80b68609')
Source: "{#SourceDir}\BSD-2-Clause.txt"; DestDir: "{app}\notices\1.0.0"; Flags: onlyifdoesntexist; BeforeInstall: CheckExtra('notices\1.0.0\BSD-2-Clause.txt', 'f32fb3b417a194167cfad068223fc975ba96c5960513a10f66a3c28720aec1df')
Source: "{#SourceDir}\CHANGELOG.md"; DestDir: "{app}\notices\1.0.0"; Flags: onlyifdoesntexist; BeforeInstall: CheckExtra('notices\1.0.0\CHANGELOG.md', '6c5d6c8fff2e945d1f9abd9d25137ab65941429148e01b0a98a1cc6bcb1040d9')
Source: "{#SourceDir}\EDITION-SOURCES-1.0.0.json"; DestDir: "{app}"; Flags: onlyifdoesntexist; BeforeInstall: CheckExtra('EDITION-SOURCES-1.0.0.json', 'dae15207dc662027cf262889f3d32f6c840010cfad4adc2fce6e78b97b1c0f04')
Source: "{#SourceDir}\Inter-OFL.txt"; DestDir: "{app}"; Flags: onlyifdoesntexist; BeforeInstall: CheckExtra('Inter-OFL.txt', '5b9321a4298cfeb6b34354164a1c3afc3db114569984c502b9b35d988fd58c57')
Source: "{#SourceDir}\ISC.txt"; DestDir: "{app}\notices\1.0.0"; Flags: onlyifdoesntexist; BeforeInstall: CheckExtra('notices\1.0.0\ISC.txt', '0ff61769b238634e042ab759dddfd104a8e69d091e3600ae3410e401a6164381')
Source: "{#SourceDir}\LICENSE.txt"; DestDir: "{app}\notices\1.0.0"; Flags: onlyifdoesntexist; BeforeInstall: CheckExtra('notices\1.0.0\LICENSE.txt', '7c1a7976f6d6091f292106c38acced3aaf9e1d7d2c989d956a4c3769f46243f2')
Source: "{#SourceDir}\LLVM-exception.txt"; DestDir: "{app}\notices\1.0.0"; Flags: onlyifdoesntexist; BeforeInstall: CheckExtra('notices\1.0.0\LLVM-exception.txt', 'e34c58338bd89d43e709e226610d8f32b3e3c47f4ad9a99a8dc1d4ac7842488e')
Source: "{#SourceDir}\MIT.txt"; DestDir: "{app}\notices\1.0.0"; Flags: onlyifdoesntexist; BeforeInstall: CheckExtra('notices\1.0.0\MIT.txt', 'b85dcd3e453d05982552c52b5fc9e0bdd6d23c6f8e844b984a88af32570b0cc0')
Source: "{#SourceDir}\OFL-1.1.txt"; DestDir: "{app}\notices\1.0.0"; Flags: onlyifdoesntexist; BeforeInstall: CheckExtra('notices\1.0.0\OFL-1.1.txt', '8eea8287e5876b539670cadb82e99f9a7afddec6f6730811be1daf25d2e9bcfd')
Source: "{#SourceDir}\README.md"; DestDir: "{app}\notices\1.0.0"; Flags: onlyifdoesntexist; BeforeInstall: CheckExtra('notices\1.0.0\README.md', 'caa36bcd94e671d04dec93ef3bad9c349dbe4537e15b7d1d7e8e76ca35f700aa')
Source: "{#SourceDir}\Rust notices.html"; DestDir: "{app}\notices\1.0.0"; Flags: onlyifdoesntexist; BeforeInstall: CheckExtra('notices\1.0.0\Rust notices.html', '5647be074c8edf7339fd863055923a8fc80bc5610a8d4661ec3b767b9d392c27')
Source: "{#SourceDir}\TEXT-SOURCES.txt"; DestDir: "{app}\notices\1.0.0"; Flags: onlyifdoesntexist; BeforeInstall: CheckExtra('notices\1.0.0\TEXT-SOURCES.txt', '8957fbb612d451fe40009e0f14340d5236420d29b7cd23d6e00631a329dfaa38')
Source: "{#SourceDir}\THIRD-PARTY.txt"; DestDir: "{app}\notices\1.0.0"; Flags: onlyifdoesntexist; BeforeInstall: CheckExtra('notices\1.0.0\THIRD-PARTY.txt', '511a88ced01400f771b6817165c3d4cfcc2549f15608f18ea119a30c6a9e3d10')
Source: "{#SourceDir}\Unicode-3.0.txt"; DestDir: "{app}\notices\1.0.0"; Flags: onlyifdoesntexist; BeforeInstall: CheckExtra('notices\1.0.0\Unicode-3.0.txt', 'f5062c9a188d81dfe66b56db4182dcf9e4b17c0d9b0d311a8e20b3a1b075c443')
Source: "{#SourceDir}\UNSIGNED-NOTICE.txt"; DestDir: "{app}\notices\1.0.0"; Flags: onlyifdoesntexist; BeforeInstall: CheckExtra('notices\1.0.0\UNSIGNED-NOTICE.txt', '5404f09281c5848e6b1a90aa40183f52110258008d7b64a3de2aab4fc20aa870')
