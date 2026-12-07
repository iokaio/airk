# CUDA provider packaging evidence

Not used by AIRK 1.9 (decision 86, CPU-only scoring); kept as a record.

The optional Windows and Linux CUDA packages have no current evidence
producer after decision 72. The standard Windows installer does not use these
receipts. Optional packaging still requires exact environment, projection and
native execution receipts with their SHA-256 pins. A fresh producer must be
qualified before a release includes the optional provider.

`cuda-native-execution.py`, `windows_product_projection.py` and
`linux_package_projection.py` retain the receipt readers. The legacy selector
names in those readers identify the commands recorded in historical receipts.
The readers do not launch those commands. See the [receipt contract](CONTRACT.md)
and [maintained process helpers](helpers/README.md).

The [Workbench scoring smoke](../workbench-scoring/README.md#service-smoke)
exercises the Windows scoring model and provider. Its result supplies no
descriptor, legal-file census or native package projection receipt.
