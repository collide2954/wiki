-- D24: the links of the latest revision of each page. A save replaces the
-- links of its page, so this table changes, unlike the revisions.
create table links (
    wiki bigint not null default 1,
    source text not null,
    target text not null,
    primary key (wiki, source, target)
);

create index links_by_target on links (wiki, target, source);
