# Backend for CraftCorner

This will be a GRPC go server using connect-go that is spoken to by both craft_corner and drafting_table. It will be deployed in google Cloud Run

It will provide access to the database and signed URLs to access document storage (in Cloud Storage) as needed.

## Filestructure

```
./db_models -- the ent models for the postgres db
./migrations -- the auto-generated atlas migrations for changing the database
./protos -- the GRPC protos used by drafting_table and craft_corner to communicate with the server
./internal -- the actual golang backend
```

 