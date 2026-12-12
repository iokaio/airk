# gte model catalog

The service builds its classifier from the five files in the version 2
catalog. Each row specifies a single filename, exact byte count and
SHA-256. The embedded files are the FP16 checkpoint, publisher configuration,
tokenizer, Apache license and attribution. [Catalog](gte-catalog.json)

The build converter takes the publisher's FP32 safetensors at revision
`f7481e6055501a30fb19d090657df9ec1f79ab2c`. The service authenticates
each embedded file before reading its contents and widens the learned
weights to FP32 on first admitted load. [Conversion procedure](../indexing-plan/README.md)
