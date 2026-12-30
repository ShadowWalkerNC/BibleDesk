use super::*;
use crate::church::{InviteDigest, VerifiedChurchOwner};
use crate::server::{configured_router, Deployment};
use crate::sync::http::loopback::{call, fixture, seed};
use serde_json::json;
use std::net::{Ipv4Addr, SocketAddr};

fn church(deployment: u128, tenant: u128, owner: u128) -> Instance {
    let actor = VerifiedAccount::from_verified_session(AccountId(owner)).unwrap();
    let id = ChurchId(tenant);
    let proof = VerifiedChurchOwner::from_verified_authority(&actor, id).unwrap();
    let mut roster = Directory::default();
    roster
        .create_church(&actor, proof, "Fictional congregation")
        .unwrap();
    // Published metadata must not make the private role route public.
    roster.set_published(&actor, id, true).unwrap();
    ChurchPilot::new(deployment, id, roster).unwrap()
}

fn auth(header: &str) -> &str {
    header.trim().strip_prefix("Authorization: ").unwrap()
}

// Only the synthetic issuer sets these server-side rows. The wire carries no IDs.
fn login(p: &Instance, i: u8, deployment: u128, tenant: u128, subject: &str) -> String {
    let mut p = p.lock().unwrap();
    let h = seed(&mut p.verifier, i, subject, u64::MAX);
    let token = auth(&h).strip_prefix("Bearer ").unwrap();
    use sha2::{Digest, Sha256};
    let row = p
        .verifier
        .sessions
        .get_mut(&format!("{:x}", Sha256::digest(token.as_bytes())))
        .unwrap();
    row.device.owner.deployment = format!("{deployment:032x}");
    row.device.owner.tenant = format!("{tenant:032x}");
    h
}

async fn start(mode: Deployment) -> (SocketAddr, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let router = configured_router(fixture(), addr.to_string(), mode).unwrap();
    (
        addr,
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() }),
    )
}

#[tokio::test(flavor = "current_thread")]
async fn two_church_boundary() {
    assert!(ChurchPilot::new(1, ChurchId(11), Directory::default()).is_err());
    let (local, l) = start(Deployment::LocalSingleUser).await;
    call(local, MEMBERSHIP, "", json!({}), 404).await;
    let a = church(100, 11, 1);
    let b = church(200, 22, 2);
    let alice = format!("{:032x}", 1);
    let bob = format!("{:032x}", 2);
    let owner_a = login(&a, 1, 100, 11, &alice);
    let invited = login(&a, 2, 100, 11, &bob);
    let owner_b = login(&b, 3, 200, 22, &bob);
    let outsider = login(&b, 4, 200, 22, &alice);
    let demo = login(&a, 5, 100, 11, "user_demo_01");
    let foreign_tenant = login(&a, 6, 100, 22, &alice);
    let foreign_host = login(&a, 7, 200, 11, &alice);
    let (left, x) = start(Deployment::Church(a.clone())).await;
    let (right, y) = start(Deployment::Church(b.clone())).await;
    let health = call(left, "/api/v1/health", "", Value::Null, 200).await;
    assert_eq!(health["mode"], "loopback-church-pilot");
    assert_eq!(health["sync_routes"], false);
    call(left, "/api/v1/sync/consent", "", json!({}), 404).await;
    for h in [
        "",
        &demo,
        &foreign_tenant,
        &foreign_host,
        &owner_b,
        &format!("{owner_a}{owner_a}"),
    ] {
        call(left, MEMBERSHIP, h, json!({}), 401).await;
    }
    call(
        left,
        MEMBERSHIP,
        &owner_a,
        json!({"tenant":22,"role":"Owner","subject":"other"}),
        400,
    )
    .await;
    call(left, MEMBERSHIP, &invited, json!({}), 403).await;
    call(right, MEMBERSHIP, &outsider, json!({}), 403).await;
    assert_eq!(
        call(left, MEMBERSHIP, &owner_a, json!({}), 200).await["role"],
        "Owner"
    );
    {
        // Exercise the pinned domain, without an administration endpoint.
        let mut state = a.lock().unwrap();
        let actor = state.account(&[auth(&owner_a)]).unwrap();
        let member = state.account(&[auth(&invited)]).unwrap();
        let code = InviteDigest::from_trusted_digest([41; 32]).unwrap();
        let tenant = state.tenant;
        state
            .directory
            .issue_invite(
                &actor,
                tenant,
                member.account_id(),
                Role::Admin,
                code,
                10,
                100,
            )
            .unwrap();
        assert!(state
            .directory
            .redeem_invite(&member, ChurchId(22), code, 11, true)
            .is_err());
        state
            .directory
            .redeem_invite(&member, tenant, code, 11, true)
            .unwrap();
        assert!(state
            .revoke_member(&[auth(&invited)], actor.account_id())
            .is_err());
    }
    let joined = call(left, MEMBERSHIP, &invited, json!({}), 200).await;
    assert_eq!(joined["role"], "Admin");
    assert_eq!(joined["church"], format!("{:032x}", 11));
    assert_eq!(
        call(right, MEMBERSHIP, &owner_b, json!({}), 200).await["role"],
        "Owner"
    );
    call(right, MEMBERSHIP, &invited, json!({}), 401).await;
    a.lock()
        .unwrap()
        .revoke_member(&[auth(&owner_a)], AccountId(2))
        .unwrap();
    call(left, MEMBERSHIP, &invited, json!({}), 401).await;
    let renewed = login(&a, 8, 100, 11, &bob);
    call(left, MEMBERSHIP, &renewed, json!({}), 403).await;
    assert_eq!(
        call(right, MEMBERSHIP, &owner_b, json!({}), 200).await["role"],
        "Owner"
    );
    for task in [l, x, y] {
        task.abort();
        let _ = task.await;
    }
}


#[tokio::test(flavor = "current_thread")]
async fn private_sermons_require_membership_and_publisher_and_survive_restart() {
    let root=std::env::temp_dir().join(format!("bibledesk-sermons-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&root).unwrap();
    let a=church(100,11,1);let other=church(200,22,2);
    let owner_id=format!("{:032x}",1);let member_id=format!("{:032x}",2);
    let owner=login(&a,1,100,11,&owner_id);let member=login(&a,2,100,11,&member_id);
    let other_owner=login(&other,3,200,22,&member_id);
    let admin_id=format!("{:032x}",3);let publisher_id=format!("{:032x}",4);
    let admin=login(&a,6,100,11,&admin_id);let publisher=login(&a,7,100,11,&publisher_id);
    let (addr,task)=start(Deployment::Church(a.clone())).await;
    let list=json!({"action":"list"});
    let publish=json!({"action":"publish","title":"Fictional service","body":"Synthetic sermon outline","scheduled_at":1798763400});
    call(addr,SERMONS,&owner,list.clone(),503).await;
    {
        let mut state=a.lock().unwrap();
        state.attach_schedule_local(&root,true).unwrap();
        let actor=state.account(&[auth(&owner)]).unwrap();let join=state.account(&[auth(&member)]).unwrap();
        let code=InviteDigest::from_trusted_digest([42;32]).unwrap();let tenant=state.tenant;
        state.directory.issue_invite(&actor,tenant,join.account_id(),Role::Member,code,10,100).unwrap();
        state.directory.redeem_invite(&join,tenant,code,11,true).unwrap();
        for (header,role,digest) in [(&admin,Role::Admin,43),(&publisher,Role::Publisher,44)] {
            let who=state.account(&[auth(header)]).unwrap();
            let code=InviteDigest::from_trusted_digest([digest;32]).unwrap();
            state.directory.issue_invite(&actor,tenant,who.account_id(),role,code,10,100).unwrap();
            state.directory.redeem_invite(&who,tenant,code,11,true).unwrap();
        }
    }
    call(addr,SERMONS,"",list.clone(),401).await;
    call(addr,SERMONS,&other_owner,list.clone(),401).await;
    call(addr,SERMONS,&owner,json!({"action":"list","tenant":22}),400).await;
    call(addr,SERMONS,&member,publish.clone(),403).await;
    call(addr,SERMONS,&admin,publish.clone(),403).await;
    assert!(call(addr,SERMONS,&publisher,list.clone(),200).await["sermons"].as_array().unwrap().is_empty());
    call(addr,SERMONS,&owner,json!({"action":"publish","title":"bad","body":"x","scheduled_at":i64::MAX}),400).await;
    let result=call(addr,SERMONS,&publisher,publish,200).await;
    assert_eq!(result["sermon"]["scheduled_at"],1798763400);
    assert_eq!(call(addr,SERMONS,&member,list.clone(),200).await["sermons"].as_array().unwrap().len(),1);
    a.lock().unwrap().revoke_member(&[auth(&owner)],AccountId(2)).unwrap();
    call(addr,SERMONS,&member,list.clone(),401).await;
    let fresh=login(&a,4,100,11,&member_id);
    call(addr,SERMONS,&fresh,list.clone(),403).await;
    let (guest,g)=start(Deployment::LocalSingleUser).await;
    call(guest,SERMONS,"",list.clone(),404).await;
    for t in [task,g]{t.abort();let _=t.await;}
    drop(a); // release exclusive private snapshot lock before reopening
    assert!(other.lock().unwrap().attach_schedule_local(&root,false).is_err());
    let reopened=church(100,11,1);
    reopened.lock().unwrap().attach_schedule_local(&root,false).unwrap();
    let owner2=login(&reopened,5,100,11,&owner_id);
    let (addr,task)=start(Deployment::Church(reopened.clone())).await;
    let rows=call(addr,SERMONS,&owner2,list,200).await;
    assert_eq!(rows["sermons"][0]["title"],"Fictional service");
    assert_eq!(rows["sermons"].as_array().unwrap().len(),1);
    task.abort();let _=task.await;drop(reopened);drop(other);
    std::fs::remove_dir_all(&root).unwrap();
}


#[tokio::test(flavor="current_thread")]
async fn private_shared_prayer_consent_scope_withdraw_and_restart(){
    let root=std::env::temp_dir().join(format!("bibledesk-prayers-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&root).unwrap();
    let a=church(100,11,1);let b=church(200,22,2);
    let owner_id=format!("{:032x}",1);let member_id=format!("{:032x}",2);
    let owner=login(&a,1,100,11,&owner_id);let member=login(&a,2,100,11,&member_id);
    let other=login(&b,3,200,22,&member_id);
    let (addr,t)=start(Deployment::Church(a.clone())).await;
    let list=json!({"action":"list"});let share=json!({"action":"share","title":"Synthetic rain relief","body":"Fictional prayer for volunteers","consent":true});
    call(addr,PRAYERS,&owner,list.clone(),503).await;
    {
        let mut state=a.lock().unwrap();state.attach_prayers_local(&root,true).unwrap();
        let actor=state.account(&[auth(&owner)]).unwrap();let who=state.account(&[auth(&member)]).unwrap();let tenant=state.tenant;
        let code=InviteDigest::from_trusted_digest([45;32]).unwrap();
        state.directory.issue_invite(&actor,tenant,who.account_id(),Role::Member,code,10,100).unwrap();
        state.directory.redeem_invite(&who,tenant,code,11,true).unwrap();
    }
    call(addr,PRAYERS,"",list.clone(),401).await;
    call(addr,PRAYERS,&other,list.clone(),401).await;
    call(addr,PRAYERS,&member,json!({"action":"share","title":"No","body":"No consent","consent":false}),403).await;
    call(addr,PRAYERS,&member,json!({"action":"share","title":"No","body":"Private draft"}),400).await;
    call(addr,PRAYERS,&member,json!({"action":"share","title":"No","body":"Private draft","consent":true,"visibility":"global"}),400).await;
    assert!(call(addr,PRAYERS,&owner,list.clone(),200).await["prayers"].as_array().unwrap().is_empty());
    let id=call(addr,PRAYERS,&member,share,200).await["id"].as_u64().unwrap();
    let rows=call(addr,PRAYERS,&owner,list.clone(),200).await;
    assert_eq!(rows["prayers"][0]["mine"],false);assert!(rows["prayers"][0].get("author").is_none());
    assert_eq!(call(addr,PRAYERS,&member,list.clone(),200).await["prayers"][0]["mine"],true);
    call(addr,PRAYERS,&owner,json!({"action":"withdraw","id":id}),403).await; // no role-based access to another author's consent
    a.lock().unwrap().revoke_member(&[auth(&owner)],AccountId(2)).unwrap();
    call(addr,PRAYERS,&member,list.clone(),401).await;
    assert!(call(addr,PRAYERS,&owner,list.clone(),200).await["prayers"].as_array().unwrap().is_empty());
    let renewed=login(&a,4,100,11,&member_id);
    call(addr,PRAYERS,&renewed,list.clone(),403).await;
    call(addr,PRAYERS,&renewed,json!({"action":"withdraw","id":id}),200).await;
    let first=call(addr,PRAYERS,&owner,json!({"action":"share","title":"Retained fictional request","body":"Synthetic only","consent":true}),200).await["id"].as_u64().unwrap();assert!(first>id);
    let (local,l)=start(Deployment::LocalSingleUser).await;call(local,PRAYERS,"",list.clone(),404).await;
    for task in [t,l]{task.abort();let _=task.await;}drop(a);
    let bytes=std::fs::read_to_string(root.join("church-prayers-v1.state")).unwrap();assert!(!bytes.contains("Fictional prayer for volunteers"));
    assert!(b.lock().unwrap().attach_prayers_local(&root,false).is_err());
    let reopened=church(100,11,1);reopened.lock().unwrap().attach_prayers_local(&root,false).unwrap();
    let login2=login(&reopened,5,100,11,&owner_id);let (addr,t)=start(Deployment::Church(reopened.clone())).await;
    let rows=call(addr,PRAYERS,&login2,list,200).await;assert_eq!(rows["prayers"].as_array().unwrap().len(),1);assert_eq!(rows["prayers"][0]["id"],first);
    t.abort();let _=t.await;drop(reopened);drop(b);std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test(flavor="current_thread")]
async fn durable_church_directory_operator_invites_revocation_and_restart(){
    let root=std::env::temp_dir().join(format!("bibledesk-directory-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&root).unwrap();let path=root.join("church-directory-v1.state");
    assert!(ChurchPilot::reopen_directory_local(&root,100,ChurchId(11)).is_err());assert!(!path.exists());
    let a=church(100,11,1);let owner_id=format!("{:032x}",1);let member_id=format!("{:032x}",2);let admin_id=format!("{:032x}",3);
    let owner=login(&a,1,100,11,&owner_id);let member=login(&a,2,100,11,&member_id);let admin=login(&a,3,100,11,&admin_id);
    let member_code=InviteDigest::from_trusted_digest([51;32]).unwrap();let admin_code=InviteDigest::from_trusted_digest([52;32]).unwrap();let pending_code=InviteDigest::from_trusted_digest([53;32]).unwrap();
    let expires=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()+3600;
    {
        let mut st=a.lock().unwrap();
        assert!(st.issue_invite_local(&[auth(&owner)],AccountId(2),Role::Member,member_code,expires).is_err());
        st.create_directory_local(&root).unwrap();assert!(st.create_directory_local(&root).is_err());
        st.issue_invite_local(&[auth(&owner)],AccountId(2),Role::Member,member_code,expires).unwrap();
        assert!(st.preview_invite_local(&[auth(&admin)],member_code).is_err());
        assert!(st.redeem_invite_local(&[auth(&member)],member_code,false).is_err());
        assert_eq!(st.preview_invite_local(&[auth(&member)],member_code).unwrap().role,Role::Member);
        assert_eq!(st.redeem_invite_local(&[auth(&member)],member_code,true),Ok(Role::Member));
        assert!(st.redeem_invite_local(&[auth(&member)],member_code,true).is_err());
        assert!(st.issue_invite_local(&[auth(&member)],AccountId(3),Role::Admin,admin_code,expires).is_err());
        st.issue_invite_local(&[auth(&owner)],AccountId(3),Role::Admin,admin_code,expires).unwrap();
        assert_eq!(st.redeem_invite_local(&[auth(&admin)],admin_code,true),Ok(Role::Admin));
        assert!(st.issue_invite_local(&[auth(&admin)],AccountId(4),Role::Publisher,pending_code,expires).is_err());
        st.issue_invite_local(&[auth(&admin)],AccountId(4),Role::Member,pending_code,expires).unwrap();
        assert!(st.revoke_member(&[auth(&admin)],AccountId(1)).is_err());
        // A mismatched expected-byte file fails before observable membership or
        // session revocation. Restore exact bytes only in this disposable fixture.
        let original=std::fs::read(&path).unwrap();std::fs::write(&path,b"external synthetic edit").unwrap();
        assert_eq!(st.revoke_member(&[auth(&owner)],AccountId(2)),Err(Refusal::Storage));
        assert_eq!(st.role(&[auth(&member)]),Ok(Role::Member));std::fs::write(&path,original).unwrap();
        assert!(ChurchPilot::reopen_directory_local(&root,100,ChurchId(11)).is_err()); // lock held
        st.revoke_member(&[auth(&owner)],AccountId(2)).unwrap();
        assert_eq!(st.role(&[auth(&member)]),Err(Refusal::Unverified));
    }
    drop(a);
    assert!(ChurchPilot::reopen_directory_local(&root,200,ChurchId(11)).is_err());
    assert!(ChurchPilot::reopen_directory_local(&root,100,ChurchId(22)).is_err());
    let a=ChurchPilot::reopen_directory_local(&root,100,ChurchId(11)).unwrap();
    let (addr,task)=start(Deployment::Church(a.clone())).await;
    call(addr,MEMBERSHIP,&owner,json!({}),401).await; // no persisted bearer sessions
    let owner=login(&a,4,100,11,&owner_id);let member=login(&a,5,100,11,&member_id);let admin=login(&a,6,100,11,&admin_id);let recipient=login(&a,7,100,11,&format!("{:032x}",4));
    call(addr,MEMBERSHIP,&member,json!({}),403).await;
    assert_eq!(call(addr,MEMBERSHIP,&owner,json!({}),200).await["role"],"Owner");
    assert_eq!(call(addr,MEMBERSHIP,&admin,json!({}),200).await["role"],"Admin");
    {
        let mut st=a.lock().unwrap();
        assert_eq!(st.preview_invite_local(&[auth(&recipient)],pending_code).unwrap().role,Role::Member);
        st.revoke_member(&[auth(&owner)],AccountId(3)).unwrap();
        assert!(st.preview_invite_local(&[auth(&recipient)],pending_code).is_err());
        assert!(st.redeem_invite_local(&[auth(&recipient)],pending_code,true).is_err());
    }
    task.abort();let _=task.await;drop(a);
    let a=ChurchPilot::reopen_directory_local(&root,100,ChurchId(11)).unwrap();let recipient=login(&a,8,100,11,&format!("{:032x}",4));let admin=login(&a,9,100,11,&admin_id);
    {let st=a.lock().unwrap();assert!(st.preview_invite_local(&[auth(&recipient)],pending_code).is_err());assert_eq!(st.role(&[auth(&admin)]),Err(Refusal::ConsentRequired));}
    drop(a);
    let original=std::fs::read(&path).unwrap();let mut corrupted=original.clone();corrupted.push(b' ');std::fs::write(&path,&corrupted).unwrap();
    assert!(ChurchPilot::reopen_directory_local(&root,100,ChurchId(11)).is_err());assert_eq!(std::fs::read(&path).unwrap(),corrupted);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test(flavor="current_thread")]
async fn private_sermon_reschedule_cancel_revision_roles_and_legacy_reopen(){
    let root=std::env::temp_dir().join(format!("bibledesk-sermon-revision-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&root).unwrap();
    let path=root.join("church-sermons-v1.state");
    // Exact historical schema lacked revision and cancelled; read-only open must not rewrite it.
    let legacy=serde_json::to_vec(&json!({"schema":"bibledesk.church-sermons.v1","deployment":format!("{:032x}",100),"tenant":format!("{:032x}",11),
        "sermons":[{"id":1,"title":"Fictional old service","body":"Synthetic outline only","scheduled_at":1798763400i64}]})).unwrap();
    std::fs::write(&path,&legacy).unwrap();
    let instance=church(100,11,1);let foreign=church(200,22,2);
    let owner_id=format!("{:032x}",1);let member_id=format!("{:032x}",2);
    let owner=login(&instance,1,100,11,&owner_id);
    let member=login(&instance,2,100,11,&member_id);
    let admin=login(&instance,3,100,11,&format!("{:032x}",3));
    let publisher=login(&instance,4,100,11,&format!("{:032x}",4));
    let outsider=login(&foreign,5,200,22,&member_id);
    {
        let mut state=instance.lock().unwrap();
        state.attach_schedule_local(&root,false).unwrap();
        let actor=state.account(&[auth(&owner)]).unwrap();let tenant=state.tenant;
        for (head,role,code) in [(&member,Role::Member,61),(&admin,Role::Admin,62),(&publisher,Role::Publisher,63)]{
            let target=state.account(&[auth(head)]).unwrap();
            let invite=InviteDigest::from_trusted_digest([code;32]).unwrap();
            state.directory.issue_invite(&actor,tenant,target.account_id(),role,invite,10,100).unwrap();
            state.directory.redeem_invite(&target,tenant,invite,11,true).unwrap();
        }
    }
    assert_eq!(std::fs::read(&path).unwrap(),legacy);
    let (addr,task)=start(Deployment::Church(instance.clone())).await;
    let list=json!({"action":"list"});let revised=json!({"action":"reschedule","id":1,"expected_revision":1,"scheduled_at":1798849800i64});
    let rows=call(addr,SERMONS,&member,list.clone(),200).await;
    assert_eq!(rows["sermons"][0]["revision"],1);assert_eq!(rows["sermons"][0]["cancelled"],false);
    call(addr,SERMONS,&member,revised.clone(),403).await;
    call(addr,SERMONS,&admin,revised.clone(),403).await;
    call(addr,SERMONS,&outsider,revised.clone(),401).await;
    call(addr,SERMONS,&publisher,json!({"action":"reschedule","id":1,"expected_revision":1,"scheduled_at":i64::MAX}),400).await;
    call(addr,SERMONS,&publisher,json!({"action":"reschedule","id":1,"expected_revision":1,"scheduled_at":1798849800i64,"tenant":22}),400).await;
    assert_eq!(std::fs::read(&path).unwrap(),legacy);
    let row=call(addr,SERMONS,&publisher,revised.clone(),200).await;
    assert_eq!(row["sermon"]["revision"],2);assert_eq!(row["sermon"]["scheduled_at"],1798849800i64);
    assert_eq!(row["sermon"]["title"],"Fictional old service");assert_eq!(row["sermon"]["body"],"Synthetic outline only");
    call(addr,SERMONS,&owner,revised.clone(),409).await;
    let cancel=json!({"action":"cancel","id":1,"expected_revision":2,"confirmed":true});
    call(addr,SERMONS,&member,cancel.clone(),403).await;
    call(addr,SERMONS,&admin,cancel.clone(),403).await;
    call(addr,SERMONS,&owner,json!({"action":"cancel","id":1,"expected_revision":2,"confirmed":false}),403).await;
    call(addr,SERMONS,&owner,json!({"action":"cancel","id":1,"expected_revision":1,"confirmed":true}),409).await;
    // Simulated external change must fail before visible mutation; restore only this disposable file.
    let before=std::fs::read(&path).unwrap();std::fs::write(&path,b"synthetic external edit").unwrap();
    call(addr,SERMONS,&owner,cancel.clone(),503).await;
    assert_eq!(call(addr,SERMONS,&member,list.clone(),200).await["sermons"].as_array().unwrap().len(),1);
    std::fs::write(&path,before).unwrap();
    let cancelled=call(addr,SERMONS,&owner,cancel.clone(),200).await;
    assert_eq!(cancelled,json!({"id":1,"revision":3,"cancelled":true}));
    assert!(call(addr,SERMONS,&member,list.clone(),200).await["sermons"].as_array().unwrap().is_empty());
    call(addr,SERMONS,&owner,cancel,409).await;
    call(addr,SERMONS,&publisher,json!({"action":"reschedule","id":1,"expected_revision":3,"scheduled_at":1798849800i64}),400).await;
    let added=call(addr,SERMONS,&publisher,json!({"action":"publish","title":"New fictional event","body":"Synthetic text","scheduled_at":1798763400i64}),200).await;
    assert_eq!(added["sermon"]["id"],2);
    task.abort();let _=task.await;drop(instance);
    let stored:Value=serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(stored["sermons"][0]["id"],1);assert_eq!(stored["sermons"][0]["cancelled"],true);assert_eq!(stored["sermons"][0]["revision"],3);
    assert!(foreign.lock().unwrap().attach_schedule_local(&root,false).is_err());
    let reopened=church(100,11,1);reopened.lock().unwrap().attach_schedule_local(&root,false).unwrap();
    let valid=login(&reopened,8,100,11,&owner_id);
    let (addr,task)=start(Deployment::Church(reopened.clone())).await;
    let list=call(addr,SERMONS,&valid,list,200).await;
    assert_eq!(list["sermons"].as_array().unwrap().len(),1);assert_eq!(list["sermons"][0]["id"],2);
    call(addr,SERMONS,&valid,json!({"action":"cancel","id":1,"expected_revision":3,"confirmed":true}),400).await;
    task.abort();let _=task.await;drop(reopened);drop(foreign);
    std::fs::remove_dir_all(&root).unwrap();
}

#[tokio::test(flavor="current_thread")]
async fn actual_private_sermon_client_verified_handoff_review_and_reconcile(){
    use super::schedule_client::{ScheduleClient,ScheduleError};
    let root=std::env::temp_dir().join(format!("bibledesk-sermon-client-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&root).unwrap();
    let a=church(100,11,1);let foreign=church(200,22,2);
    let owner=login(&a,1,100,11,&format!("{:032x}",1));let member=login(&a,2,100,11,&format!("{:032x}",2));
    login(&foreign,3,200,22,&format!("{:032x}",2));
    {
        let mut state=a.lock().unwrap();state.attach_schedule_local(&root,true).unwrap();
        let actor=state.account(&[auth(&owner)]).unwrap();let target=state.account(&[auth(&member)]).unwrap();let tenant=state.tenant;
        let invite=InviteDigest::from_trusted_digest([67;32]).unwrap();
        state.directory.issue_invite(&actor,tenant,target.account_id(),Role::Member,invite,10,100).unwrap();
        state.directory.redeem_invite(&target,tenant,invite,11,true).unwrap();
    }
    let (addr,task)=start(Deployment::Church(a.clone())).await;
    let mut owner_client=ScheduleClient::from_verified_pilot(addr,&a.lock().unwrap(),auth(&owner)).unwrap();
    let mut parallel=ScheduleClient::from_verified_pilot(addr,&a.lock().unwrap(),auth(&owner)).unwrap();
    let mut member_client=ScheduleClient::from_verified_pilot(addr,&a.lock().unwrap(),auth(&member)).unwrap();
    assert!(ScheduleClient::from_verified_pilot(addr,&foreign.lock().unwrap(),auth(&owner)).is_err());
    let nonlocal=SocketAddr::from((Ipv4Addr::UNSPECIFIED,addr.port()));
    assert!(ScheduleClient::from_verified_pilot(nonlocal,&a.lock().unwrap(),auth(&owner)).is_err());
    let church=a.clone();
    tokio::task::spawn_blocking(move||{
        assert!(owner_client.rows().is_none());assert!(!owner_client.review(1));
        assert_eq!(owner_client.cancel_reviewed(true),Err(ScheduleError::RefreshRequired));
        owner_client.refresh().unwrap();assert!(owner_client.rows().unwrap().is_empty());
        assert_eq!(owner_client.publish("Not authorized by human".into(),"Synthetic".into(),1798763400,false),Err(ScheduleError::Invalid));
        let row=owner_client.publish("First fictional sermon".into(),"Fictional only".into(),1798763400,true).unwrap();
        assert_eq!(row.id,1);assert_eq!(row.revision,1);assert!(owner_client.rows().is_none());
        owner_client.refresh().unwrap();assert!(owner_client.review(1));owner_client.cancel_review();
        assert_eq!(owner_client.cancel_reviewed(true),Err(ScheduleError::RefreshRequired));
        assert!(owner_client.review(1));assert_eq!(owner_client.cancel_reviewed(false),Err(ScheduleError::Invalid));
        assert!(owner_client.rows().is_some());
        member_client.refresh().unwrap();assert!(member_client.review(1));
        assert_eq!(member_client.reschedule_reviewed(1798849800,true),Err(ScheduleError::Forbidden));
        assert!(member_client.rows().is_none());
        parallel.refresh().unwrap();assert!(parallel.review(1));
        assert_eq!(parallel.reschedule_reviewed(1798849800,true).unwrap().revision,2);
        // Our old reviewed revision is now stale; clear old list and do not retry.
        assert_eq!(owner_client.cancel_reviewed(true),Err(ScheduleError::RefreshRequired));
        assert!(owner_client.rows().is_none());assert_eq!(owner_client.cancel_reviewed(true),Err(ScheduleError::RefreshRequired));
        owner_client.refresh().unwrap();assert_eq!(owner_client.rows().unwrap()[0].revision,2);
        assert!(owner_client.review(1));owner_client.cancel_reviewed(true).unwrap();
        assert!(owner_client.rows().is_none());owner_client.refresh().unwrap();assert!(owner_client.rows().unwrap().is_empty());
        // Previously established member client cannot keep reading after actual
        // server-side roster/session revocation.
        church.lock().unwrap().revoke_member(&[auth(&owner)],AccountId(2)).unwrap();
        assert_eq!(member_client.refresh(),Err(ScheduleError::Unverified));
        assert!(member_client.rows().is_none());
        owner_client.detach();assert_eq!(owner_client.refresh(),Err(ScheduleError::Unverified));
    }).await.unwrap();
    task.abort();let _=task.await;drop(a);drop(foreign);std::fs::remove_dir_all(&root).unwrap();
}

#[tokio::test(flavor="current_thread")]
async fn private_prayer_author_status_revision_withdrawal_and_reopen(){
    let root=std::env::temp_dir().join(format!("bibledesk-prayer-status-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&root).unwrap();let path=root.join("church-prayers-v1.state");
    let owner_id=format!("{:032x}",1);let member_id=format!("{:032x}",2);
    let legacy=serde_json::to_vec(&json!({"schema":"bibledesk.church-shared-prayers.v1","deployment":format!("{:032x}",100),"tenant":format!("{:032x}",11),
        "last_id":1,"entries":[{"id":1,"author":member_id,"title":"Synthetic old request","body":"Fictional original only"}]})).unwrap();
    std::fs::write(&path,&legacy).unwrap();
    let a=church(100,11,1);let b=church(200,22,2);
    let owner=login(&a,1,100,11,&owner_id);let member=login(&a,2,100,11,&member_id);
    let foreign=login(&b,3,200,22,&member_id);
    {
        let mut state=a.lock().unwrap();state.attach_prayers_local(&root,false).unwrap();
        let actor=state.account(&[auth(&owner)]).unwrap();let who=state.account(&[auth(&member)]).unwrap();let tenant=state.tenant;
        let code=InviteDigest::from_trusted_digest([71;32]).unwrap();
        state.directory.issue_invite(&actor,tenant,who.account_id(),Role::Member,code,10,100).unwrap();
        state.directory.redeem_invite(&who,tenant,code,11,true).unwrap();
    }
    assert_eq!(std::fs::read(&path).unwrap(),legacy);
    let (addr,task)=start(Deployment::Church(a.clone())).await;let list=json!({"action":"list"});
    let visible=call(addr,PRAYERS,&owner,list.clone(),200).await;
    assert_eq!(visible["prayers"][0]["revision"],1);assert_eq!(visible["prayers"][0]["status"],"Active");assert_eq!(visible["prayers"][0]["mine"],false);assert!(visible["prayers"][0].get("author").is_none());
    let answered=json!({"action":"set_status","id":1,"expected_revision":1,"status":"Answered","confirmed":true});
    call(addr,PRAYERS,&owner,answered.clone(),403).await;call(addr,PRAYERS,&foreign,answered.clone(),401).await;
    call(addr,PRAYERS,&member,json!({"action":"set_status","id":1,"expected_revision":1,"status":"Answered","confirmed":false}),403).await;
    call(addr,PRAYERS,&member,json!({"action":"set_status","id":1,"expected_revision":1,"status":"Answered","confirmed":true,"body":"not allowed"}),400).await;
    assert_eq!(std::fs::read(&path).unwrap(),legacy);
    let ack=call(addr,PRAYERS,&member,answered.clone(),200).await;
    assert_eq!(ack,json!({"id":1,"revision":2,"status":"Answered"}));
    let row=call(addr,PRAYERS,&owner,list.clone(),200).await;
    assert_eq!(row["prayers"][0]["status"],"Answered");assert_eq!(row["prayers"][0]["body"],"Fictional original only");
    call(addr,PRAYERS,&member,answered,409).await;
    let reopen=json!({"action":"set_status","id":1,"expected_revision":2,"status":"Active","confirmed":true});
    let original=std::fs::read(&path).unwrap();std::fs::write(&path,b"synthetic external edit").unwrap();
    call(addr,PRAYERS,&member,reopen.clone(),503).await;
    assert_eq!(call(addr,PRAYERS,&owner,list.clone(),200).await["prayers"][0]["status"],"Answered");
    std::fs::write(&path,original).unwrap();
    assert_eq!(call(addr,PRAYERS,&member,reopen,200).await["revision"],3);
    // Membership removal hides the shared prayer and prevents status mutation,
    // but the same reverified author may still withdraw consent.
    a.lock().unwrap().revoke_member(&[auth(&owner)],AccountId(2)).unwrap();
    call(addr,PRAYERS,&member,list.clone(),401).await;
    assert!(call(addr,PRAYERS,&owner,list.clone(),200).await["prayers"].as_array().unwrap().is_empty());
    let renewed=login(&a,4,100,11,&member_id);
    call(addr,PRAYERS,&renewed,json!({"action":"set_status","id":1,"expected_revision":3,"status":"Answered","confirmed":true}),403).await;
    call(addr,PRAYERS,&renewed,json!({"action":"withdraw","id":1}),200).await;
    let first=call(addr,PRAYERS,&owner,json!({"action":"share","title":"Synthetic owner request","body":"Fictional retained","consent":true}),200).await["id"].as_u64().unwrap();
    assert!(first>1);
    call(addr,PRAYERS,&owner,json!({"action":"set_status","id":first,"expected_revision":1,"status":"Answered","confirmed":true}),200).await;
    task.abort();let _=task.await;drop(a);
    let bytes=std::fs::read_to_string(&path).unwrap();assert!(!bytes.contains("Fictional original only"));
    assert!(b.lock().unwrap().attach_prayers_local(&root,false).is_err());
    let reopened=church(100,11,1);reopened.lock().unwrap().attach_prayers_local(&root,false).unwrap();
    let owner2=login(&reopened,5,100,11,&owner_id);let (addr,task)=start(Deployment::Church(reopened.clone())).await;
    let rows=call(addr,PRAYERS,&owner2,list,200).await;
    assert_eq!(rows["prayers"].as_array().unwrap().len(),1);assert_eq!(rows["prayers"][0]["id"],first);
    assert_eq!(rows["prayers"][0]["revision"],2);assert_eq!(rows["prayers"][0]["status"],"Answered");
    task.abort();let _=task.await;drop(reopened);drop(b);std::fs::remove_dir_all(root).unwrap();
}
